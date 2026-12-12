//! Loops in the shape DXC writes them (`LARP_LOOP_SHAPE=1`), for
//! vkd3d-proton's DXIL-to-SPIR-V step on Linux.
//!
//! The translation keeps the console program's control flow: any reducible
//! graph, which DXIL allows and the Windows drivers take. vkd3d-proton has to
//! turn it into SPIR-V's nested constructs and gets some shapes wrong
//! (invalid SPIR-V that NVIDIA's Vulkan compiler stops on, or a crash of its
//! own): above all loops with several back edges, loops left towards several
//! places, and loops left only by returning. DXC's loops have none of these.
//! This pass gives every loop
//!
//! - one return block for the whole program, so that a loop left by
//!   returning has an exit edge (and vkd3d-proton has no early returns to
//!   rewrite: it wraps them in a loop of its own that goes wrong the same way);
//! - one latch: the blocks that went back to the header go to a new block
//!   that does, whose phis join what they brought;
//! - one exit: the edges that left the loop go to a new block whose phi
//!   (`sel`) says which way each came from, and a chain of branches on it
//!   goes on to the old targets. Phis of the old targets take their loop
//!   values through phis of the exit block, and so do values defined in the
//!   loop and read after it (the exit block now stands between them).
//!
//! The program computes the same values and has the same effects for every
//! input; it only takes a few more branches. Innermost loops first, one
//! change at a time, the graph examined again after each.

use super::opt::map_operands;
use super::{Module, Op, Term, V, for_each_operand, pred, successors};

/// Whether the pass runs (`LARP_LOOP_SHAPE=1`).
fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_LOOP_SHAPE").is_ok_and(|v| v.trim() == "1"))
}

const NONE: usize = usize::MAX;

/// The blocks reached from the entry, their edges and dominators.
/// Rules named in `LARP_LOOP_SHAPE_OFF` (a comma list of `join`,
/// `do-while`) are skipped: dxil-spirv's structurizer trips over different
/// shaders with and without each, so a cache can be made from several runs.
fn off(rule: &str) -> bool {
    static OFF: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    OFF.get_or_init(|| {
        std::env::var("LARP_LOOP_SHAPE_OFF")
            .unwrap_or_default()
            .split(',')
            .map(|r| r.trim().to_owned())
            .collect()
    })
    .iter()
    .any(|r| r == rule)
}

struct Graph {
    /// Per block: its successors, each once.
    succ: Vec<Vec<usize>>,
    /// Per reached block: the reached blocks that branch to it, each once.
    preds: Vec<Vec<usize>>,
    /// Reached blocks in reverse postorder.
    order: Vec<usize>,
    /// Per block: its place in `order` ([`NONE`]: not reached).
    number: Vec<usize>,
    /// Per reached block: its immediate dominator (the entry's is itself).
    idom: Vec<usize>,
}

impl Graph {
    fn of(m: &Module) -> Graph {
        let n = m.blocks.len();
        let succ: Vec<Vec<usize>> = (0..n)
            .map(|b| {
                let mut s: Vec<usize> = Vec::new();
                for &t in successors(m.blocks[b].term).iter() {
                    if !s.contains(&t) {
                        s.push(t);
                    }
                }
                s
            })
            .collect();
        let mut seen = vec![false; n];
        let mut post = Vec::new();
        let mut stack = vec![(0usize, 0usize)];
        seen[0] = true;
        while let Some(top) = stack.last_mut() {
            let (b, k) = *top;
            top.1 += 1;
            match succ[b].get(k) {
                Some(&s) if !seen[s] => {
                    seen[s] = true;
                    stack.push((s, 0));
                }
                Some(_) => {}
                None => {
                    post.push(b);
                    stack.pop();
                }
            }
        }
        post.reverse();
        let order = post;
        let mut number = vec![NONE; n];
        for (k, &b) in order.iter().enumerate() {
            number[b] = k;
        }
        let mut preds = vec![Vec::new(); n];
        for &b in &order {
            for &s in &succ[b] {
                preds[s].push(b);
            }
        }
        // Cooper, Harvey and Kennedy's iteration.
        let mut idom = vec![NONE; n];
        idom[0] = 0;
        let mut changed = true;
        while changed {
            changed = false;
            for &b in &order[1..] {
                let mut new = NONE;
                for &p in &preds[b] {
                    if idom[p] == NONE {
                        continue;
                    }
                    if new == NONE {
                        new = p;
                        continue;
                    }
                    let (mut x, mut y) = (p, new);
                    while x != y {
                        while number[x] > number[y] {
                            x = idom[x];
                        }
                        while number[y] > number[x] {
                            y = idom[y];
                        }
                    }
                    new = x;
                }
                if idom[b] != new {
                    idom[b] = new;
                    changed = true;
                }
            }
        }
        Graph {
            succ,
            preds,
            order,
            number,
            idom,
        }
    }

    fn reached(&self, b: usize) -> bool {
        self.number[b] != NONE
    }

    /// Whether every path from the entry to `b` passes `a`.
    fn dominates(&self, a: usize, mut b: usize) -> bool {
        if !self.reached(a) || !self.reached(b) {
            return false;
        }
        loop {
            if a == b {
                return true;
            }
            if b == 0 {
                return false;
            }
            b = self.idom[b];
        }
    }
}

/// A natural loop.
struct Loop {
    header: usize,
    /// The blocks that branch back to the header (it may be one of them).
    latches: Vec<usize>,
    /// Per block: whether it is in the loop.
    body: Vec<bool>,
    size: usize,
}

/// Every loop of the graph (one per header, its back edges together),
/// innermost first.
fn loops(g: &Graph) -> Vec<Loop> {
    let n = g.succ.len();
    let mut latches: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &b in &g.order {
        for &s in &g.succ[b] {
            if g.dominates(s, b) {
                latches[s].push(b);
            }
        }
    }
    let mut out = Vec::new();
    for &h in &g.order {
        if latches[h].is_empty() {
            continue;
        }
        let mut body = vec![false; n];
        body[h] = true;
        let mut size = 1;
        let mut stack: Vec<usize> = latches[h].clone();
        while let Some(b) = stack.pop() {
            if body[b] {
                continue;
            }
            body[b] = true;
            size += 1;
            stack.extend(g.preds[b].iter().copied());
        }
        out.push(Loop {
            header: h,
            latches: std::mem::take(&mut latches[h]),
            body,
            size,
        });
    }
    out.sort_by_key(|l| (l.size, g.number[l.header]));
    out
}

impl Module {
    /// [`self`](self) module's pass, if `LARP_LOOP_SHAPE=1`; the number
    /// of changes made.
    pub(crate) fn shape_loops(&mut self) -> usize {
        if !on() {
            return 0;
        }
        self.shape_loops_now()
    }

    pub(super) fn shape_loops_now(&mut self) -> usize {
        if self.blocks.is_empty() {
            return 0;
        }
        // Exit phis can't carry pointers (dxil-spirv can't type a pointer
        // phi), so first give every use of an address its own copy of it.
        self.local_geps();
        let mut changes = 0;
        {
            // One return block where a loop has no exit edge (it is left by
            // returning) or where there are several returns: vkd3d-proton
            // wraps a program with early returns in a loop of its own to
            // make them breaks, and that loop can come out without a
            // reachable merge, as a loop left by returning does.
            let g = Graph::of(self);
            let all = loops(&g);
            let rets = g
                .order
                .iter()
                .filter(|&&b| matches!(self.blocks[b].term, Some(Term::Ret)))
                .count();
            let closed = all.iter().any(|l| {
                !g.order
                    .iter()
                    .any(|&u| l.body[u] && g.succ[u].iter().any(|&t| !l.body[t]))
            });
            if rets > 1 || closed {
                changes += self.one_return();
            }
        }
        changes += self.split_exit_tails();
        // Each change leaves one loop in shape and others as they were, so
        // this ends; the bound only guards against a mistake here.
        for _ in 0..4 * self.blocks.len() + 16 {
            let g = Graph::of(self);
            let mut changed = false;
            for l in loops(&g) {
                // A loop whose latch decides whether to go round again (a
                // do-while, or a loop that also leaves from its latch) gets
                // a latch block of its own that only goes back, as DXC
                // writes them: dxil-spirv's structurizer crashes on some of
                // them otherwise, and with other exits besides the latch's
                // it can make a continue construct left by a branch that is
                // not a structured exit (invalid SPIR-V).
                let do_while = l.latches.len() == 1 && !off("do-while") && {
                    let latch = l.latches[0];
                    matches!(self.blocks[latch].term, Some(Term::CondBr(..)))
                        && (g.succ[latch].iter().any(|&t| !l.body[t])
                            || g.order.iter().all(|&u| {
                                !l.body[u] || u == latch || g.succ[u].iter().all(|&t| l.body[t])
                            }))
                };
                if l.latches.len() > 1 || do_while {
                    self.one_latch(&l);
                    changed = true;
                } else {
                    changed =
                        self.one_exit(&g, &l) || (!off("join") && self.join_latch_exits(&g, &l));
                }
                if changed {
                    break;
                }
            }
            if !changed {
                break;
            }
            changes += 1;
        }
        if std::env::var("LARP_LOOP_SHAPE_DEMOTE").is_ok_and(|v| v == "1") {
            changes += self.demote_phis();
        }
        changes
    }

    /// Every scalar phi becomes a per-invocation variable: each block
    /// that came in stores its value at its end, and the block loads it
    /// where the phi was. With no phis left, dxil-spirv's structurizer has
    /// none to place (its `insert_phi` asserts on some shaders); drivers
    /// put the variables back in registers. Booleans are kept as `i32`.
    /// The number of phis replaced.
    pub(super) fn demote_phis(&mut self) -> usize {
        let i32t = self.int(32);
        let mut n = 0;
        let mut replaced: Vec<(u32, V)> = Vec::new();
        for b in 0..self.blocks.len() {
            for p in self.blocks[b].phis.clone() {
                let ty = self.insts[p as usize].ty;
                let (scalar, boolean) = match self.types[ty.0 as usize] {
                    super::TypeDef::Int(1) => (true, true),
                    super::TypeDef::Int(_) | super::TypeDef::Float | super::TypeDef::Double => {
                        (true, false)
                    }
                    _ => (false, false),
                };
                if !scalar {
                    continue;
                }
                let Op::Phi(incoming) = self.insts[p as usize].op.clone() else {
                    continue;
                };
                let slot_ty = if boolean { i32t } else { ty };
                let slot = self.private_global(&format!("phi{n}"), slot_ty);
                let mut done: Vec<usize> = Vec::new();
                for (v, from) in incoming {
                    if done.contains(&from)
                        || matches!(v, V::Const(c) if matches!(self.consts[c as usize].1, super::Const::Undef))
                    {
                        continue;
                    }
                    done.push(from);
                    let v = if boolean {
                        self.cast(from, super::Cast::ZExt, v, i32t)
                    } else {
                        v
                    };
                    self.store(from, slot, v);
                }
                // The load (and the test, for a boolean) where the phi was.
                let before = self.blocks[b].body.len();
                let mut value = self.load(b, slot);
                if boolean {
                    let zero = self.i32(0);
                    value = self.cmp(b, super::pred::NE, value, zero);
                }
                let made: Vec<u32> = self.blocks[b].body.drain(before..).collect();
                self.blocks[b].body.splice(0..0, made);
                self.blocks[b].phis.retain(|&q| q != p);
                replaced.push((p, value));
                n += 1;
            }
        }
        let mut by = vec![None; self.insts.len()];
        for (p, v) in replaced {
            by[p as usize] = Some(v);
        }
        let swap = |x: V| match x {
            V::Inst(i) if (i as usize) < by.len() => by[i as usize].unwrap_or(x),
            _ => x,
        };
        for blk in 0..self.blocks.len() {
            for i in self.blocks[blk]
                .phis
                .clone()
                .into_iter()
                .chain(self.blocks[blk].body.clone())
            {
                map_operands(&mut self.insts[i as usize].op, swap);
            }
            if let Some(Term::CondBr(c, t, f)) = self.blocks[blk].term {
                self.blocks[blk].term = Some(Term::CondBr(swap(c), t, f));
            }
        }
        n
    }

    /// Copy each address computation (`getelementptr`, or a handle) into
    /// every other block that uses it, so addresses never cross blocks
    /// and never need a phi. Their operands (indices, the alloca or
    /// global) still may.
    fn local_geps(&mut self) {
        let mut def = vec![usize::MAX; self.insts.len()];
        for (b, blk) in self.blocks.iter().enumerate() {
            for &i in blk.phis.iter().chain(&blk.body) {
                def[i as usize] = b;
            }
        }
        for b in 0..self.blocks.len() {
            let mut copies: Vec<(u32, u32)> = Vec::new();
            let mut body = Vec::new();
            for i in self.blocks[b].body.clone() {
                let mut op = self.insts[i as usize].op.clone();
                map_operands(&mut op, |v| {
                    self.local_gep(v, b, &def, &mut copies, &mut body)
                });
                self.insts[i as usize].op = op;
                body.push(i);
            }
            self.blocks[b].body = body;
        }
    }
    /// An address, or a pure call that makes something holding one (a
    /// `%dx.types.Handle`): free to recompute, impossible to phi.
    fn address_like(&self, i: u32) -> bool {
        match &self.insts[i as usize].op {
            Op::Gep(..) => true,
            Op::Call(f, _) => {
                matches!(self.funcs[*f as usize].attr, Some(super::Attr::ReadNone))
                    && self.holds_pointer(self.insts[i as usize].ty)
            }
            _ => false,
        }
    }
    fn holds_pointer(&self, t: super::Ty) -> bool {
        match &self.types[t.0 as usize] {
            super::TypeDef::Ptr(..) => true,
            super::TypeDef::Struct(_, f) => f.iter().any(|&t| self.holds_pointer(t)),
            super::TypeDef::Array(_, t) => self.holds_pointer(*t),
            _ => false,
        }
    }
    fn local_gep(
        &mut self,
        v: V,
        b: usize,
        def: &[usize],
        copies: &mut Vec<(u32, u32)>,
        body: &mut Vec<u32>,
    ) -> V {
        let V::Inst(g) = v else { return v };
        if (g as usize) >= def.len() || def[g as usize] == b || !self.address_like(g) {
            return v;
        }
        if let Some(&(_, c)) = copies.iter().find(|c| c.0 == g) {
            return V::Inst(c);
        }
        let mut op = self.insts[g as usize].op.clone();
        map_operands(&mut op, |w| self.local_gep(w, b, def, copies, body));
        let c = self.insts.len() as u32;
        let ty = self.insts[g as usize].ty;
        self.insts.push(super::Inst { ty, op });
        body.push(c);
        copies.push((g, c));
        V::Inst(c)
    }

    /// Every return becomes a branch to one block that returns. 1 if
    /// anything changed.
    fn one_return(&mut self) -> usize {
        let g = Graph::of(self);
        let rets: Vec<usize> = g
            .order
            .iter()
            .copied()
            .filter(|&b| matches!(self.blocks[b].term, Some(Term::Ret)))
            .collect();
        if let [only] = rets[..]
            && self.blocks[only].body.is_empty()
            && self.blocks[only].phis.is_empty()
        {
            return 0;
        }
        if rets.is_empty() {
            return 0;
        }
        let ret = self.new_block();
        self.blocks[ret].term = Some(Term::Ret);
        for b in rets {
            self.blocks[b].term = Some(Term::Br(ret));
        }
        1
    }

    /// A small block that ends the program (it goes straight to the return
    /// block), reached from several places, gets a copy per place: a
    /// shared "discard and finish" block reached from inside nested
    /// selections and after loops makes dxil-spirv's structurizer pull the
    /// code after a loop into the loop (invalid SPIR-V). The copies do the
    /// same; only blocks that do something (an empty one is no help), with
    /// at most four predecessors and no phis, whose values are not read
    /// elsewhere.
    /// The number of blocks split.
    fn split_exit_tails(&mut self) -> usize {
        let g = Graph::of(self);
        let mut changes = 0;
        for &d in &g.order.clone() {
            let blk = &self.blocks[d];
            let Some(Term::Br(r)) = blk.term else {
                continue;
            };
            if !blk.phis.is_empty()
                || blk.body.is_empty()
                || blk.body.len() > 8
                || !(2..=4).contains(&g.preds[d].len())
                || r == d
                || !matches!(self.blocks[r].term, Some(Term::Ret))
                || !self.blocks[r].phis.is_empty()
            {
                continue;
            }
            let defs = blk.body.clone();
            let mut read_elsewhere = false;
            for (b, other) in self.blocks.iter().enumerate() {
                if b == d {
                    continue;
                }
                let mut note =
                    |v: V| read_elsewhere |= matches!(v, V::Inst(i) if defs.contains(&i));
                for &i in other.phis.iter().chain(&other.body) {
                    for_each_operand(&self.insts[i as usize].op, &mut note);
                }
                if let Some(Term::CondBr(c, ..)) = other.term {
                    note(c);
                }
            }
            if read_elsewhere {
                continue;
            }
            for &p in &g.preds[d][1..] {
                let c = self.new_block();
                let mut map: Vec<(u32, V)> = Vec::new();
                for &i in &defs {
                    let mut op = self.insts[i as usize].op.clone();
                    map_operands(&mut op, |v| match v {
                        V::Inst(j) => map.iter().find(|m| m.0 == j).map_or(v, |m| m.1),
                        v => v,
                    });
                    let ty = self.insts[i as usize].ty;
                    let nv = self.push(c, ty, op);
                    map.push((i, nv));
                }
                self.blocks[c].term = Some(Term::Br(r));
                let to = |t: usize| if t == d { c } else { t };
                self.blocks[p].term = match self.blocks[p].term {
                    Some(Term::Br(t)) => Some(Term::Br(to(t))),
                    Some(Term::CondBr(v, t, f)) => Some(Term::CondBr(v, to(t), to(f))),
                    t => t,
                };
            }
            changes += 1;
        }
        changes
    }

    /// The loop's back edges go to one new latch.
    fn one_latch(&mut self, l: &Loop) {
        let h = l.header;
        let latch = self.new_block();
        for &s in &l.latches {
            let to = |t: usize| if t == h { latch } else { t };
            self.blocks[s].term = match self.blocks[s].term {
                Some(Term::Br(t)) => Some(Term::Br(to(t))),
                Some(Term::CondBr(c, t, f)) => {
                    let (t, f) = (to(t), to(f));
                    Some(if t == f {
                        Term::Br(t)
                    } else {
                        Term::CondBr(c, t, f)
                    })
                }
                t => t,
            };
        }
        for p in self.blocks[h].phis.clone() {
            let Op::Phi(incoming) = &self.insts[p as usize].op else {
                continue;
            };
            let (back, mut rest): (Vec<_>, Vec<_>) = incoming
                .iter()
                .copied()
                .partition(|(_, b)| l.latches.contains(b));
            if back.is_empty() {
                continue;
            }
            let ty = self.insts[p as usize].ty;
            let joined = self.phi(latch, ty);
            self.set_phi(joined, back);
            rest.push((joined, latch));
            self.insts[p as usize].op = Op::Phi(rest);
        }
        self.blocks[latch].term = Some(Term::Br(h));
    }

    /// Blocks that each either leave the loop or go round again (to the
    /// latch) decide that in one block they all go to instead; dxil-spirv's
    /// structurizer trips over two such blocks. Whether anything changed.
    fn join_latch_exits(&mut self, g: &Graph, l: &Loop) -> bool {
        let latch = l.latches[0];
        let mut exit = None;
        let mut deciders = Vec::new();
        for &u in &g.order {
            if !l.body[u] {
                continue;
            }
            if let Some(Term::CondBr(c, t, f)) = self.blocks[u].term {
                let (x, leaves) = if f == latch && !l.body[t] {
                    (t, true)
                } else if t == latch && !l.body[f] {
                    (f, false)
                } else {
                    continue;
                };
                if exit.is_some_and(|e| e != x) {
                    return false;
                }
                exit = Some(x);
                deciders.push((u, c, leaves));
            }
        }
        let Some(x) = exit else { return false };
        if deciders.len() < 2 {
            return false;
        }
        let j = self.new_block();
        let bool_t = self.int(1);
        let leave = self.phi(j, bool_t);
        let mut incoming = Vec::new();
        for &(u, c, leaves) in &deciders {
            let c = if leaves {
                c
            } else {
                let (no, yes) = (self.bool(false), self.bool(true));
                self.select(u, c, no, yes)
            };
            incoming.push((c, u));
            self.blocks[u].term = Some(Term::Br(j));
        }
        self.set_phi(leave, incoming);
        self.blocks[j].term = Some(Term::CondBr(leave, x, latch));
        // Phi entries from the deciders now come through `j`.
        let from: Vec<usize> = deciders.iter().map(|d| d.0).collect();
        for target in [x, latch] {
            for p in self.blocks[target].phis.clone() {
                let Op::Phi(entries) = &self.insts[p as usize].op else {
                    continue;
                };
                let (moved, mut rest): (Vec<_>, Vec<_>) =
                    entries.iter().copied().partition(|(_, b)| from.contains(b));
                if moved.is_empty() {
                    continue;
                }
                let ty = self.insts[p as usize].ty;
                let through = self.phi(j, ty);
                self.set_phi(through, moved);
                rest.push((through, j));
                self.insts[p as usize].op = Op::Phi(rest);
            }
        }
        true
    }

    /// The loop's exit edges go to one new block, if they went to more than
    /// one place. Whether anything changed.
    fn one_exit(&mut self, g: &Graph, l: &Loop) -> bool {
        let body = &l.body;
        let (mut exiting, mut targets): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        for &u in &g.order {
            if !body[u] {
                continue;
            }
            for &t in &g.succ[u] {
                if !body[t] {
                    if !exiting.contains(&u) {
                        exiting.push(u);
                    }
                    if !targets.contains(&t) {
                        targets.push(t);
                    }
                }
            }
        }
        if targets.len() < 2 {
            return false;
        }
        let way = |t: usize| targets.iter().position(|&x| x == t).unwrap() as u32;
        let i32t = self.int(32);
        let exit = self.new_block();

        // Which way each exiting block left, and its exit edges to `exit`.
        let sel = self.phi(exit, i32t);
        let mut ways = Vec::new();
        for &u in &exiting {
            let from = match self.blocks[u].term {
                Some(Term::Br(t)) => {
                    self.blocks[u].term = Some(Term::Br(exit));
                    self.i32(way(t))
                }
                Some(Term::CondBr(c, t, f)) => {
                    let (out_t, out_f) = (!body[t], !body[f]);
                    let v = match (out_t, out_f) {
                        (true, true) if t != f => {
                            let (a, b) = (self.i32(way(t)), self.i32(way(f)));
                            self.select(u, c, a, b)
                        }
                        (true, _) => self.i32(way(t)),
                        _ => self.i32(way(f)),
                    };
                    let (t, f) = (if out_t { exit } else { t }, if out_f { exit } else { f });
                    self.blocks[u].term = Some(if t == f {
                        Term::Br(t)
                    } else {
                        Term::CondBr(c, t, f)
                    });
                    v
                }
                _ => unreachable!("an exiting block without a branch"),
            };
            ways.push((from, u));
        }
        self.set_phi(sel, ways);

        // The chain: `exit` tests way 0, the next block way 1, ...; the
        // last test's other side is the last way.
        let m = targets.len();
        let mut chain = vec![exit];
        for _ in 1..m - 1 {
            chain.push(self.new_block());
        }
        let mut reached_from = vec![0usize; m];
        for k in 0..m - 1 {
            let kv = self.i32(k as u32);
            let c = self.cmp(chain[k], pred::EQ, sel, kv);
            let other = if k + 1 < m - 1 {
                chain[k + 1]
            } else {
                targets[m - 1]
            };
            self.blocks[chain[k]].term = Some(Term::CondBr(c, targets[k], other));
            reached_from[k] = chain[k];
        }
        reached_from[m - 1] = chain[m - 2];

        // Phis of the targets take their loop values through `exit`.
        for (k, &v) in targets.iter().enumerate() {
            for p in self.blocks[v].phis.clone() {
                let Op::Phi(incoming) = &self.insts[p as usize].op else {
                    continue;
                };
                let (inner, mut rest): (Vec<_>, Vec<_>) =
                    incoming.iter().copied().partition(|(_, b)| body[*b]);
                if inner.is_empty() {
                    continue;
                }
                let ty = self.insts[p as usize].ty;
                let undef = self.undef(ty);
                let through = self.phi(exit, ty);
                let values = exiting
                    .iter()
                    .map(|&u| (inner.iter().find(|x| x.1 == u).map_or(undef, |x| x.0), u))
                    .collect();
                self.set_phi(through, values);
                rest.push((through, reached_from[k]));
                self.insts[p as usize].op = Op::Phi(rest);
            }
        }

        // Values defined in the loop and read outside it.
        let mut def = vec![NONE; self.insts.len()];
        for (b, blk) in self.blocks.iter().enumerate() {
            for &i in blk.phis.iter().chain(&blk.body) {
                def[i as usize] = b;
            }
        }
        let inside =
            |v: V| matches!(v, V::Inst(i) if def[i as usize] < body.len() && body[def[i as usize]]);
        let mut escaping: Vec<u32> = Vec::new();
        let mut note = |v: V| {
            if let V::Inst(i) = v
                && inside(v)
                && !escaping.contains(&i)
            {
                escaping.push(i);
            }
        };
        // `g` predates the blocks made here: they are outside the loop.
        let outside = |b: usize| b >= body.len() || !body[b];
        for b in 0..self.blocks.len() {
            if !outside(b) || (b < g.number.len() && !g.reached(b) && !chain.contains(&b)) {
                continue;
            }
            let blk = &self.blocks[b];
            for &i in &blk.phis {
                if let Op::Phi(incoming) = &self.insts[i as usize].op {
                    for &(v, from) in incoming {
                        if outside(from) {
                            note(v);
                        }
                    }
                }
            }
            for &i in &blk.body {
                for_each_operand(&self.insts[i as usize].op, &mut note);
            }
            if let Some(Term::CondBr(c, ..)) = blk.term {
                note(c);
            }
        }
        for d in escaping {
            let ty = self.insts[d as usize].ty;
            let undef = self.undef(ty);
            let through = self.phi(exit, ty);
            let values = exiting
                .iter()
                .map(|&u| {
                    (
                        if g.dominates(def[d as usize], u) {
                            V::Inst(d)
                        } else {
                            undef
                        },
                        u,
                    )
                })
                .collect();
            self.set_phi(through, values);
            let swap = |v: V| if v == V::Inst(d) { through } else { v };
            for b in 0..self.blocks.len() {
                if !outside(b) {
                    continue;
                }
                for i in self.blocks[b].phis.clone() {
                    if i == match through {
                        V::Inst(t) => t,
                        _ => unreachable!(),
                    } {
                        continue;
                    }
                    if let Op::Phi(incoming) = &mut self.insts[i as usize].op {
                        for x in incoming.iter_mut() {
                            if outside(x.1) {
                                x.0 = swap(x.0);
                            }
                        }
                    }
                }
                for i in self.blocks[b].body.clone() {
                    map_operands(&mut self.insts[i as usize].op, swap);
                }
                if let Some(Term::CondBr(c, t, f)) = self.blocks[b].term {
                    self.blocks[b].term = Some(Term::CondBr(swap(c), t, f));
                }
            }
        }
        true
    }
}
