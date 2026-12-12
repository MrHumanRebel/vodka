// 51ada146938b49a2, compute: RaytraceShadows_Shared.
//
// The layer's translation of the console program with its query sites as host ray queries (the translator's
// substitution of the walks, emit/sites.rs, by the program's entry in emit/sites/table.rs), turned into
// HLSL (dxil-spirv, then SPIRV-Cross) with its bindings restored as
// the translation makes them (README "Bindings"): heap views through ResourceDescriptorHeap typed as the
// translation's handles, at the slots it reads from the table lists (t252 space1), with this host's view
// heap clamps (null slot 999999); user data b0 space0, 20 dwords as the translation without a table entry
// numbers them (the substituted translation numbers every dword the code reads the same); each RayQuery
// with the flags the DXIL allocates it with; [WaveSize(32)] [numthreads(32, 1, 1)]; the structure views in
// 51ada146938b49a2.compute.views (view 0 at t248 space1, table at root parameter 1 dword 32; view 1 at t249
// space1, table at root parameter 1 dword 8). Every name is a number of the decompile. Each TraceRayInline
// is marked with its site.
//
// The reading of the sites:
//
// # Query sites: 51ada146938b49a2 (RaytraceShadows_Shared) [V unless marked]
// Offsets are the console program's. Branch targets are offset + 4 + 4 · simm16. Wave32, 32-bit node
// tests (top level walked by the wave, bottom level per lane), three sites, no candidate body. Accepted:
// `RT-HOST 51ada146938b49a2: 3 sites as host ray queries, in place of the walks`.
//
// ## The program
// Per thread one shadow ray: origin v4-v6, direction v8-v10 = -(CB +0x110) of the constant buffer at table +0 (0x5f8-0x614),
// the same in every lane; t max the input SGPR s8 as a float (0x5ec) [I: a root constant]; t min v7 = 0.01 · v7
// (0x5e4), written by no walk. The lanes with v13 == -1 (v9 < 1.0, 0x5a0) and either v8 == -1 or s9 == 0 run no
// walk (0x5ac-0x5d0). The input SGPR s9 (0x5b0, 0x5bc, 0x5f0, 0x61c) chooses:
// - s9 != 0: site 1 against the first structure; then, on its lanes with no committed triangle (v14 == 0, 0x121c)
//   and v13 != -1 (0x1224), site 2 against the second structure;
// - s9 == 0 (`s_cbranch_vccnz` at 0x61c to 0x1ee0): site 3 against the second structure alone.
// The result is stored per thread with `buffer_store_format_xyzw` (0x1e70, 0x1ed4), only where the committed
// pointer's kind is not 0 (0x1e20-0x1e3c, 0x1e84-0x1e9c, 0x2ad0-0x2ae8).
//
// ## Views
// - Table +0x80: `s_load_dwordx4 s[0:3], s[10:11], 0x80` at 0x620; site 1.
// - Table +0x20: `s_load_dwordx4 s[4:7], s[10:11], 0x20` at 0x5dc; sites 2 and 3 (s4, s5 not written between, base
//   `s_lshr_b64 s[16:17], s[4:5], 8` at 0x1234 and 0x1ee0).
//
// ## The sites
//
// | | Site 1 | Site 2 | Site 3 |
// |---|---|---|---|
// | View load | 0x620 | 0x5dc | 0x5dc |
// | Root (reg), skip -> X | 0x66c (s33), 0x688 | 0x1250 (s33), 0x1288 | 0x1efc (s27), 0x1f34 |
// | E (entered from); back edges | 0x6c0 (0x6bc); 0xcbc, 0x11fc, 0x1214 | 0x12c0 (0x12bc); 0x18c4, 0x1e04, 0x1e1c | 0x1f70 (0x1f6c); 0x2574, 0x2ab4, 0x2acc |
// | X | 0x1218 (s_branch 0x1200, fall-through 0x1214) | 0x1e20 (s_branch 0x1e08, fall-through 0x1e1c) | 0x2ad0 (fall-through 0x2acc) |
// | Node tests | 0x718; 0xdc8 | 0x1318; 0x19d0 | 0x1fc8; 0x2680 |
// | Ray: t max; origin; dir | v22; v4 v5 v6; v8 v9 v10 | v11; same | v11; same |
// | Mask | +48 < 0 (`s_cmp_lt_i32 s0, 0`, 0x90c): 0x80 | +48 bit 30 (0x150c-0x1514): 0x40 | +48 bit 30 (0x21bc-0x21c4): 0x40 |
// | Cull multiplier | 0 (`v_mul_i32_i24_e32 v34, 0, v34`, 0xd40): none | 1 (0x1948): back faces | 1 (0x25f8): back faces |
// | Flags | FORCE_OPAQUE \| ACCEPT_FIRST_HIT_AND_END_SEARCH | + CULL_BACK_FACING_TRIANGLES | + CULL_BACK_FACING_TRIANGLES |
// | t min (test) | v7 (0x1040) | v7 (0x1c48) | v7 (0x28f8) |
// | Commit (action 3/0) | 0x1054 | 0x1c5c | 0x290c |
// | Outputs | v14 Hit | v13 Hit | v12 Hit |
// | Count (not read after X) | v19 | v18 | v18 |
// | Field loads, body | none | none | none |
//
// - The cull multiplier is formed into the walk state's bits 2-3 (site 1 0xd2c-0xd50) and read on the triangle path
//   (`v_bfe_i32 v38, v33, 2, 2`, 0x1018) against the sign of the denominator (0x1024, 0x1034). The state's bits 4-5
//   (the instance flags & 12) are not read on the triangle path, and no opaque test or candidate path exists: every
//   triangle with t min <= t < t max that the cull keeps is committed: FORCE_OPAQUE.
// - Accept first: a commit sets the action v42 (site 1) to 0 (`v_cndmask_b32_e64 v42, 3, 0, vcc_lo`); the committed
//   pointer v14 = v21 (the popped node pointer, 0xe1c), t v22 (0x1060).
//
// ## After X
// The committed pointer only: `v_and_b32 4, vP` and `!= 0` into 0 none / 1 triangle / 2 other, tested against 0
// (site 1's also `v_cmpx_eq_u32 0, v14` at 0x121c). No instance, t, barycentric or field read.

static uint _1431;

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);
cbuffer _44_46 : register(b0, space0)
{
    float4 _46_m0[5] : packoffset(c0);
};

// The host top level of structure view 0 (table at root parameter 1, dword 32; site 1).
uniform RaytracingAccelerationStructure _39 : register(t248, space1);
// The host top level of structure view 1 (table at root parameter 1, dword 8; sites 2, 3).
uniform RaytracingAccelerationStructure _40 : register(t249, space1);

// The views the code takes from the view heap by index, typed as the translation's handles.
Buffer<float4> heap_Buffer_float4(uint i) { Buffer<float4> r = ResourceDescriptorHeap[i]; return r; }
ByteAddressBuffer heap_ByteAddressBuffer(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }
RWBuffer<float4> heap_RWBuffer_float4(uint i) { RWBuffer<float4> r = ResourceDescriptorHeap[i]; return r; }
Texture2D<float4> heap_Texture2D_float4(uint i) { Texture2D<float4> r = ResourceDescriptorHeap[i]; return r; }

static uint3 gl_WorkGroupID;
static uint gl_LocalInvocationIndex;
struct SPIRV_Cross_Input
{
    uint3 gl_WorkGroupID : SV_GroupID;
    uint gl_LocalInvocationIndex : SV_GroupIndex;
};

static RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> _1212;
static RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> _1260;
static RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> _1363;

uint spvPackHalf2x16(float2 value)
{
    uint2 Packed = f32tof16(value);
    return Packed.x | (Packed.y << 16);
}

float2 spvUnpackHalf2x16(uint value)
{
    return f16tof32(uint2(value & 0xffff, value >> 16));
}

void comp_main()
{
    uint _64 = WaveReadLaneFirst(gl_LocalInvocationIndex);
    uint _70 = ((_64 & 4294967264u) + WaveGetLaneIndex()) % 32u;
    uint4 _75 = asuint(_46_m0[1u]);
    uint _76 = _75.y;
    uint _101 = WaveReadLaneFirst(asuint(heap_Buffer_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_76 + 64u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(min((gl_WorkGroupID.x + asuint(_46_m0[3u]).x), 134217727u)).x));
    uint _108 = _75.z;
    uint _109 = _75.x;
    uint4 _113 = asuint(_46_m0[2u]);
    if (((_101 >> 27u) + 4294967295u) >= _70)
    {
        uint _151 = asuint(heap_Buffer_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_76 + 96u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(min(((_101 & 134217727u) + _70), 134217727u)).x);
        uint _153 = _151 >> 16u;
        uint _155 = 65535u & _151;
        uint _171 = (((_151 & 255u) | (((_151 >> 8u) & 255u) << 8u)) | ((_153 & 255u) << 16u)) | (((_153 >> 8u) & 255u) << 24u);
        uint _172 = _171 & 65535u;
        uint _174 = (_171 >> 16u) & 65535u;
        uint _179 = asuint(heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_76 + 192u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_172, _174), 0u)).x);
        uint _254;
        if (_108 != 0u)
        {
            uint _1449;
            if (_108 != 1u)
            {
                uint _239 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _241 = (_239 >> 31u) != 0u;
                uint _245 = min((_241 ? 606783u : _239), 999999u);
                _1449 = asuint(asfloat(heap_ByteAddressBuffer(_245).Load<uint>((min(((_241 ? (_239 << 4u) : 0u) + 32u), 2147483584u) >> 2u) * 4 + 0)));
            }
            else
            {
                uint _216 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _218 = (_216 >> 31u) != 0u;
                uint _222 = min((_218 ? 606783u : _216), 999999u);
                _1449 = asuint(asfloat(heap_ByteAddressBuffer(_222).Load<uint>((min(((_218 ? (_216 << 4u) : 0u) + 16u), 2147483584u) >> 2u) * 4 + 0)));
            }
            _254 = _1449;
        }
        else
        {
            uint _189 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _192 = (_189 >> 31u) != 0u;
            uint _198 = min((_192 ? 606783u : _189), 999999u);
            _254 = asuint(asfloat(heap_ByteAddressBuffer(_198).Load<uint>((min((_192 ? (_189 << 4u) : 0u), 2147483584u) >> 2u) * 4 + 0)));
        }
        uint _327;
        if (_108 == 0u)
        {
            uint _311 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _313 = (_311 >> 31u) != 0u;
            uint _317 = min((_313 ? 606783u : _311), 999999u);
            _327 = asuint(asfloat(heap_ByteAddressBuffer(_317).Load<uint>((min(((_313 ? (_311 << 4u) : 0u) + 48u), 2147483584u) >> 2u) * 4 + 0)));
        }
        else
        {
            uint _1448;
            if (_108 != 1u)
            {
                uint _287 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _289 = (_287 >> 31u) != 0u;
                uint _293 = min((_289 ? 606783u : _287), 999999u);
                _1448 = asuint(asfloat(heap_ByteAddressBuffer(_293).Load<uint>((min(((_289 ? (_287 << 4u) : 0u) + 80u), 2147483584u) >> 2u) * 4 + 0)));
            }
            else
            {
                uint _264 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _266 = (_264 >> 31u) != 0u;
                uint _270 = min((_266 ? 606783u : _264), 999999u);
                _1448 = asuint(asfloat(heap_ByteAddressBuffer(_270).Load<uint>((min(((_266 ? (_264 << 4u) : 0u) + 64u), 2147483584u) >> 2u) * 4 + 0)));
            }
            _327 = _1448;
        }
        uint _445;
        uint _446;
        if (asfloat(_254) == asfloat(_327))
        {
            _445 = _155;
            _446 = _153;
        }
        else
        {
            uint _333 = (_108 << 4u) | 8u;
            uint _334 = (_108 + 3u) << 4u;
            uint _343 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _345 = (_343 >> 31u) != 0u;
            uint _348 = _345 ? (_343 << 4u) : 0u;
            uint _349 = min((_345 ? 606783u : _343), 999999u);
            float _358 = asfloat(heap_ByteAddressBuffer(_349).Load<uint>((min((_348 + (_333 & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _366 = asfloat(heap_ByteAddressBuffer(_349).Load<uint>((min((_348 + ((_333 + 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _373 = asfloat(heap_ByteAddressBuffer(_349).Load<uint>((min((_348 + (_334 & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _381 = asfloat(heap_ByteAddressBuffer(_349).Load<uint>((min((_348 + ((_334 + 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _382 = _381 * _366;
            float _388 = _373 * _358;
            uint _396 = (_108 + 32u) << 4u;
            uint _415 = uint(round(((_381 == 0.0f) || (_366 == 0.0f)) ? 0.0f : _382)) * _153;
            uint _417 = uint(round(((_373 == 0.0f) || (_358 == 0.0f)) ? 0.0f : _388)) * _155;
            uint _420 = 1013904223u + (_415 * 1664525u);
            uint _424 = 1013904223u + ((_420 + _417) * 1664525u);
            uint _427 = (_424 * 1664525u) + _420;
            uint _429 = (_427 >> 16u) ^ _427;
            uint _432 = ((_424 >> 16u) ^ _424) + (_429 * 1664525u);
            uint _434 = (_432 * 1664525u) + _429;
            _445 = (1u & (((_432 >> 16u) ^ _432) + asuint(asfloat(heap_ByteAddressBuffer(_349).Load<uint>((min((_348 + (_396 & 4294967292u)), 2147483584u) >> 2u) * 4 + 0))))) + _417;
            _446 = (1u & (((_434 >> 16u) ^ _434) + asuint(asfloat(heap_ByteAddressBuffer(_349).Load<uint>((min((_348 + ((_396 + 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0))))) + _415;
        }
        bool _449 = 4294967295u != _179;
        bool _450 = 2281701376u == (2818572288u & _179);
        if (!(_449 ? (!_450) : true))
        {
            uint _460 = min((((_76 + 256u) >> 5u) << 2u), 2147483584u);
            uint _478 = asuint(asfloat(table_lists.Load<uint>((min((((_109 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _480 = (_478 >> 31u) != 0u;
            uint _484 = min((_480 ? 606783u : _478), 999999u);
            uint _502 = asuint(asfloat(table_lists.Load<uint>((min((((_76 + 160u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            uint _503 = min(_502, 999999u);
            uint _513 = asuint(asfloat(view_shifts.Load<uint>((min((min(_502, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            float _538 = float(_446) + 0.5f;
            float _540 = _538 * 2.0f;
            float _542 = float(_445) + 0.5f;
            float _543 = _542 * 2.0f;
            float _544 = mad(0.0004884005174972116947174072265625f, float(4095u & _179), -1.0f);
            float _547 = mad(0.0004884005174972116947174072265625f, float((_179 >> 12u) & 4095u), -1.0f);
            float _548 = mad(asfloat(heap_ByteAddressBuffer(_484).Load<uint>((min(((_480 ? (_478 << 4u) : 0u) + ((_108 << 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0)), float(_153), float(_155));
            uint _549 = 40u + _513;
            uint _558 = 44u + _513;
            uint _567 = 48u + _513;
            float4 _575 = heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_76 + 224u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_172, _174), 0u));
            float _577 = _575.x;
            float _579 = 1.0f - abs(_544);
            uint _581 = 76u + _513;
            uint _590 = 80u + _513;
            float _598 = 3.0f * _548;
            uint _602 = 16u + _513;
            uint _610 = 20u + _513;
            uint _619 = 24u + _513;
            uint _627 = 28u + _513;
            uint _636 = 32u + _513;
            uint _644 = 36u + _513;
            float _654 = _579 - abs(_547);
            uint _662 = min((((_76 + 288u) >> 5u) << 2u), 2147483584u);
            uint _667 = asuint(asfloat(table_lists.Load<uint>((_662 >> 2u) * 4 + 0)));
            bool _669 = (_667 >> 31u) != 0u;
            uint _672 = _669 ? (_667 << 4u) : 0u;
            uint _673 = min((_669 ? 606783u : _667), 999999u);
            uint _678 = min((_672 + 592u), 2147483584u) >> 2u;
            float4 _691 = asfloat(uint4(heap_ByteAddressBuffer(_673).Load<uint>(_678 * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_678 + 1u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_678 + 2u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_678 + 3u) * 4 + 0)));
            float _692 = _691.x;
            float _693 = _691.y;
            float _694 = _691.z;
            float _695 = _691.w;
            uint _699 = min((_672 + 608u), 2147483584u) >> 2u;
            float4 _712 = asfloat(uint4(heap_ByteAddressBuffer(_673).Load<uint>(_699 * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_699 + 1u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_699 + 2u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_699 + 3u) * 4 + 0)));
            uint _720 = min((_672 + 624u), 2147483584u) >> 2u;
            float4 _733 = asfloat(uint4(heap_ByteAddressBuffer(_673).Load<uint>(_720 * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_720 + 1u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_720 + 2u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_720 + 3u) * 4 + 0)));
            uint _741 = min((_672 + 640u), 2147483584u) >> 2u;
            float4 _754 = asfloat(uint4(heap_ByteAddressBuffer(_673).Load<uint>(_741 * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_741 + 1u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_741 + 2u) * 4 + 0), heap_ByteAddressBuffer(_673).Load<uint>((_741 + 3u) * 4 + 0)));
            float _759 = (-0.0f) - _654;
            float _767 = clamp(((asuint(_759) & 2147483647u) == 0u) ? _759 : max(_759, _759), 0.0f, 1.0f);
            uint _768 = min(uint((_548 == 0.0f) ? 0.0f : _598), 134217727u);
            float4 _769 = heap_RWBuffer_float4(min(asuint(asfloat(table_lists.Load<uint>((_460 >> 2u) * 4 + 0))), 999999u))[_768].xxxx;
            uint _771 = asuint(_769.x);
            float _774 = (-0.0f) - _767;
            float _779 = ((_449 && (_450 && (0.0f <= _544))) ? _774 : _767) + _544;
            float _780 = (-0.0f) - _540;
            float _781 = mad(_780, asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_590 < _513) ? 80u : _590), 2147483584u) >> 2u) * 4 + 0)), 1.0f);
            float _782 = mad(_543, asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_581 < _513) ? 76u : _581), 2147483584u) >> 2u) * 4 + 0)), -1.0f);
            float _783 = ((_449 && (_450 && (0.0f <= _547))) ? _774 : _767) + _547;
            float _787 = _783 * _783;
            bool _788 = _783 == 0.0f;
            float _790 = mad(asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_627 < _513) ? 28u : _627), 2147483584u) >> 2u) * 4 + 0)), _782, mad(_781, asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_636 < _513) ? 32u : _636), 2147483584u) >> 2u) * 4 + 0)), asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_644 < _513) ? 36u : _644), 2147483584u) >> 2u) * 4 + 0))));
            float _791 = mad(asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_602 < _513) ? 16u : _602), 2147483584u) >> 2u) * 4 + 0)), _782, mad(_781, asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_610 < _513) ? 20u : _610), 2147483584u) >> 2u) * 4 + 0)), asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_619 < _513) ? 24u : _619), 2147483584u) >> 2u) * 4 + 0))));
            float _792 = mad(asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_549 < _513) ? 40u : _549), 2147483584u) >> 2u) * 4 + 0)), _782, mad(_781, asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_558 < _513) ? 44u : _558), 2147483584u) >> 2u) * 4 + 0)), asfloat(heap_ByteAddressBuffer(_503).Load<uint>((min(((_567 < _513) ? 48u : _567), 2147483584u) >> 2u) * 4 + 0))));
            float _794 = _790 * _790;
            bool _795 = _790 == 0.0f;
            float _799 = rsqrt(mad(_654, _654, mad(_779, _779, _788 ? 0.0f : _787)));
            float _801 = rsqrt(mad(_792, _792, mad(_791, _791, _795 ? 0.0f : _794)));
            float _802 = _783 * _799;
            bool _803 = _799 == 0.0f;
            float _805 = (_788 || _803) ? 0.0f : _802;
            float _806 = _779 * _799;
            float _809 = ((_779 == 0.0f) || _803) ? 0.0f : _806;
            float _810 = _799 * _654;
            float _813 = (_803 || (_654 == 0.0f)) ? 0.0f : _810;
            float _814 = _801 * _790;
            bool _815 = _801 == 0.0f;
            float _817 = (_815 || _795) ? 0.0f : _814;
            float _818 = _801 * _791;
            bool _819 = _791 == 0.0f;
            float _822 = _801 * _792;
            bool _823 = _792 == 0.0f;
            float _826 = _817 * _805;
            bool _828 = _805 == 0.0f;
            float _833 = mad((_815 || _823) ? 0.0f : _822, _813, mad((_815 || _819) ? 0.0f : _818, _809, ((_817 == 0.0f) || _828) ? 0.0f : _826)) * 2.0f;
            float _834 = _833 * _805;
            bool _835 = _833 == 0.0f;
            float _838 = _833 * _813;
            float _842 = _833 * _809;
            float _846 = (-0.0f) - ((_835 || _828) ? 0.0f : _834);
            float _848 = (-0.0f) - ((_835 || (_813 == 0.0f)) ? 0.0f : _838);
            float _850 = (-0.0f) - ((_835 || (_809 == 0.0f)) ? 0.0f : _842);
            float _852 = _577 * _791;
            bool _853 = _577 == 0.0f;
            float _856 = _577 * _790;
            float _859 = _577 * _792;
            uint _862 = 32767u & _771;
            uint _867 = 4160749568u & _771;
            float2 _870 = spvUnpackHalf2x16(_862);
            float _871 = _870.x;
            float _872 = mad(_871, mad(_801, _791, _850), (_853 || _819) ? 0.0f : _852);
            float _873 = float((_771 >> 16u) & 2047u);
            uint _874 = asuint(_873);
            float _875 = mad(_871, mad(_801, _790, _846), (_853 || _795) ? 0.0f : _856);
            float _876 = mad(_871, mad(_801, _792, _848), (_853 || _823) ? 0.0f : _859);
            uint _877 = _862 & 65535u;
            float2 _878 = spvUnpackHalf2x16(_877);
            float _879 = _878.x;
            float _880 = _692 * _872;
            bool _882 = _872 == 0.0f;
            float _885 = _695 * _872;
            float _893 = _754.x + mad(_733.x, _876, mad(_712.x, _875, ((_692 == 0.0f) || _882) ? 0.0f : _880));
            float _894 = _754.w + mad(_733.w, _876, mad(_712.w, _875, ((_695 == 0.0f) || _882) ? 0.0f : _885));
            uint _918;
            if (abs(_893) < _894)
            {
                float _897 = _693 * _872;
                float _901 = _694 * _872;
                float _909 = _754.y + mad(_733.y, _876, mad(_712.y, _875, ((_693 == 0.0f) || _882) ? 0.0f : _897));
                float _910 = _754.z + mad(_733.z, _876, mad(_712.z, _875, ((_694 == 0.0f) || _882) ? 0.0f : _901));
                _918 = (_449 && (_450 && ((abs(_909) < _894) && (0.0f <= _910)))) ? 4294967295u : 0u;
            }
            else
            {
                _918 = 0u;
            }
            uint _1117;
            if (_75.w != 0u)
            {
                _1117 = _918;
            }
            else
            {
                uint _924 = asuint(asfloat(table_lists.Load<uint>((_662 >> 2u) * 4 + 0)));
                bool _926 = (_924 >> 31u) != 0u;
                uint _929 = _926 ? (_924 << 4u) : 0u;
                uint _930 = min((_926 ? 606783u : _924), 999999u);
                uint _933 = min(_929, 2147483584u) >> 2u;
                float2 _940 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_933 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_933 + 1u) * 4 + 0)));
                float _941 = _940.x;
                float _942 = _940.y;
                uint _945 = min((_929 + 16u), 2147483584u) >> 2u;
                float2 _952 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_945 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_945 + 1u) * 4 + 0)));
                uint _957 = min((_929 + 32u), 2147483584u) >> 2u;
                float2 _964 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_957 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_957 + 1u) * 4 + 0)));
                uint _970 = min((_929 + 144u), 2147483584u) >> 2u;
                float2 _977 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_970 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_970 + 1u) * 4 + 0)));
                uint _982 = min((_929 + 160u), 2147483584u) >> 2u;
                float2 _989 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_982 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_982 + 1u) * 4 + 0)));
                uint _995 = min((_929 + 176u), 2147483584u) >> 2u;
                float2 _1002 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_995 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_995 + 1u) * 4 + 0)));
                uint _1008 = min((_929 + 208u), 2147483584u) >> 2u;
                float2 _1015 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_1008 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_1008 + 1u) * 4 + 0)));
                uint _1020 = min((_929 + 224u), 2147483584u) >> 2u;
                float2 _1027 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_1020 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_1020 + 1u) * 4 + 0)));
                uint _1033 = min((_929 + 240u), 2147483584u) >> 2u;
                float2 _1040 = asfloat(uint2(heap_ByteAddressBuffer(_930).Load<uint>(_1033 * 4 + 0), heap_ByteAddressBuffer(_930).Load<uint>((_1033 + 1u) * 4 + 0)));
                float _1043 = _941 * _872;
                float _1047 = _942 * _872;
                float _1053 = mad(_964.x, _876, mad(_952.x, _875, ((_941 == 0.0f) || _882) ? 0.0f : _1043));
                float _1054 = mad(_964.y, _876, mad(_952.y, _875, ((_942 == 0.0f) || _882) ? 0.0f : _1047));
                float _1061 = abs(mad(_977.x, _1053, _1015.x));
                float _1062 = abs(mad(_977.y, _1054, _1015.y));
                uint _1064 = asuint(_1061);
                uint _1065 = asuint(_1062);
                float _1071 = (((_1064 | _1065) & 2147483647u) == 0u) ? asfloat(_1064 & _1065) : max(_1061, _1062);
                float _1073 = abs(mad(_1002.x, _1053, _1040.x));
                float _1074 = abs(mad(_1002.y, _1054, _1040.y));
                uint _1076 = asuint(_1073);
                uint _1077 = asuint(_1074);
                float _1083 = (((_1076 | _1077) & 2147483647u) == 0u) ? asfloat(_1076 & _1077) : max(_1073, _1074);
                float _1085 = abs(mad(_989.x, _1053, _1027.x));
                float _1086 = abs(mad(_989.y, _1054, _1027.y));
                uint _1088 = asuint(_1085);
                uint _1089 = asuint(_1086);
                float _1095 = (((_1088 | _1089) & 2147483647u) == 0u) ? asfloat(_1088 & _1089) : max(_1085, _1086);
                uint _1098 = asuint(_1071) | asuint(_1095);
                float _1102 = ((_1098 & 2147483647u) == 0u) ? asfloat(_1098) : min(_1071, _1095);
                uint _1105 = asuint(_1102) | asuint(_1083);
                _1117 = (_449 && (_450 && (1.0f > mad(((_1105 & 2147483647u) == 0u) ? asfloat(_1105) : min(_1102, _1083), 16.666667938232421875f, -7.0f)))) ? 4294967295u : 0u;
            }
            bool _1118 = 4294967295u == _918;
            bool _1119 = _113.y == 0u;
            bool _1120 = 4294967295u == _1117;
            if (!(_1118 ? _1120 : (_1120 && _1119)))
            {
                uint _1130 = asuint(asfloat(table_lists.Load<uint>((min(((_76 >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                uint _1131 = min(_1130, 999999u);
                uint _1140 = asuint(asfloat(view_shifts.Load<uint>((min((min(_1130, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                float _1141 = 0.00999999977648258209228515625f * _879;
                // Clamp the ray start to +0 but keep NaN for the ordered interval test.
                float _1144 = (_1141 > 0.0f || isnan(_1141)) ? _1141 : 0.0f;
                float _1145 = float(_113.x);
                uint _1146 = 272u + _1140;
                uint _1155 = 276u + _1140;
                uint _1164 = 280u + _1140;
                float _1173 = 0.0f - asfloat(heap_ByteAddressBuffer(_1131).Load<uint>((min(((_1146 < _1140) ? 272u : _1146), 2147483584u) >> 2u) * 4 + 0));
                float _1174 = 0.0f - asfloat(heap_ByteAddressBuffer(_1131).Load<uint>((min(((_1155 < _1140) ? 276u : _1155), 2147483584u) >> 2u) * 4 + 0));
                float _1175 = 0.0f - asfloat(heap_ByteAddressBuffer(_1131).Load<uint>((min(((_1164 < _1140) ? 280u : _1164), 2147483584u) >> 2u) * 4 + 0));
                uint _1389;
                uint _1390;
                uint _1391;
                bool _1429;
                if (_1120 ? false : _1119)
                {
                    bool _1369;
                    if (((((((_1144 <= _1145) && (!(isnan(_872) || isnan(_872)))) && (!(isnan(_875) || isnan(_875)))) && (!(isnan(_876) || isnan(_876)))) && (!(isnan(_1173) || isnan(_1173)))) && (!(isnan(_1174) || isnan(_1174)))) && (!(isnan(_1175) || isnan(_1175))))
                    {
                        RayDesc _6ident = {float3(_872, _875, _876), _1144, float3(_1173, _1174, _1175), _1145};
                        // One of sites 2, 3 (not told apart: the same structure view 1, flags RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES, mask 0x40).
                        _1363.TraceRayInline(_40, 21u, 64u, _6ident);
                        bool _1366;
                        do
                        {
                            _1366 = _1363.Proceed();
                        } while (_1366);
                        uint _1367 = _1363.CommittedStatus();
                        _1369 = _1367 == 1u;
                    }
                    else
                    {
                        _1369 = false;
                    }
                    uint _1370 = uint(_1369);
                    bool _1372 = 4u > (4u & _1370);
                    bool _1380 = 0u != _1370;
                    uint _1433;
                    uint _1436;
                    uint _1439;
                    bool _1452;
                    if (0u != ((_449 && (_450 && (_1118 ? (_1120 ? false : _1380) : (_1120 ? (_1119 ? false : _1380) : _1380)))) ? ((_449 && (_450 && (_1118 ? (_1120 ? false : _1372) : (_1120 ? (_1119 ? false : _1372) : _1372)))) ? 1u : 2u) : 0u))
                    {
                        _1433 = _862;
                        _1436 = _867;
                        _1439 = _874;
                        _1452 = true;
                    }
                    else
                    {
                        _1433 = _1431;
                        _1436 = _1431;
                        _1439 = _1431;
                        _1452 = false;
                    }
                    _1389 = _1433;
                    _1390 = _1436;
                    _1391 = _1439;
                    _1429 = _1452;
                }
                else
                {
                    uint _1222;
                    if (_1118 ? _1120 : false)
                    {
                        _1222 = 0u;
                    }
                    else
                    {
                        bool _1220;
                        if (((((((_1144 <= _1145) && (!(isnan(_872) || isnan(_872)))) && (!(isnan(_875) || isnan(_875)))) && (!(isnan(_876) || isnan(_876)))) && (!(isnan(_1173) || isnan(_1173)))) && (!(isnan(_1174) || isnan(_1174)))) && (!(isnan(_1175) || isnan(_1175))))
                        {
                            RayDesc _7ident = {float3(_872, _875, _876), _1144, float3(_1173, _1174, _1175), _1145};
                            // Site 1 (console entry 0x6c0): structure view 0, flags RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH, mask 0x80.
                            _1212.TraceRayInline(_39, 5u, 128u, _7ident);
                            bool _1217;
                            do
                            {
                                _1217 = _1212.Proceed();
                            } while (_1217);
                            uint _1218 = _1212.CommittedStatus();
                            _1220 = _1218 == 1u;
                        }
                        else
                        {
                            _1220 = false;
                        }
                        _1222 = uint(_1220);
                    }
                    bool _1223 = 0u == _1222;
                    bool _1224 = !_1223;
                    uint _1303;
                    uint _1304;
                    uint _1305;
                    uint _1306;
                    if (_1118 ? (_1120 || _1224) : _1224)
                    {
                        _1303 = _862;
                        _1304 = _867;
                        _1305 = _874;
                        _1306 = _1222;
                    }
                    else
                    {
                        uint _1441;
                        uint _1443;
                        uint _1445;
                        uint _1447;
                        if (_1120)
                        {
                            _1441 = _862;
                            _1443 = _867;
                            _1445 = _874;
                            _1447 = _1222;
                        }
                        else
                        {
                            float _1227 = 1.0f / _1175;
                            uint _1228 = asuint(_1227);
                            bool _1267;
                            if (((((((_1144 <= _1145) && (!(isnan(_872) || isnan(_872)))) && (!(isnan(_875) || isnan(_875)))) && (!(isnan(_876) || isnan(_876)))) && (!(isnan(_1173) || isnan(_1173)))) && (!(isnan(_1174) || isnan(_1174)))) && (!(isnan(_1175) || isnan(_1175))))
                            {
                                RayDesc _8ident = {float3(_872, _875, _876), _1144, float3(_1173, _1174, _1175), _1145};
                                // One of sites 2, 3 (not told apart: the same structure view 1, flags RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES, mask 0x40).
                                _1260.TraceRayInline(_40, 21u, 64u, _8ident);
                                bool _1264;
                                do
                                {
                                    _1264 = _1260.Proceed();
                                } while (_1264);
                                uint _1265 = _1260.CommittedStatus();
                                _1267 = _1265 == 1u;
                            }
                            else
                            {
                                _1267 = false;
                            }
                            uint _1268 = uint(_1267);
                            uint _1440;
                            uint _1442;
                            uint _1444;
                            uint _1446;
                            if (!(0u != ((_449 && (_450 && (_1223 && (0u != _1268)))) ? ((_449 && (_450 && (_1223 && (4u > (4u & _1268))))) ? 1u : 2u) : 0u)))
                            {
                                _1440 = _862;
                                _1442 = _867;
                                _1444 = _874;
                                _1446 = _1228;
                            }
                            else
                            {
                                uint _1286 = (((uint(_873) << 16u) | _867) | _877) | 32768u;
                                heap_RWBuffer_float4(min(asuint(asfloat(table_lists.Load<uint>((_460 >> 2u) * 4 + 0))), 999999u))[_768] = asfloat(_1286).xxxx;
                                _1440 = _1286;
                                _1442 = _1286;
                                _1444 = _1286;
                                _1446 = _1228;
                            }
                            _1441 = _1440;
                            _1443 = _1442;
                            _1445 = _1444;
                            _1447 = _1446;
                        }
                        _1303 = _1441;
                        _1304 = _1443;
                        _1305 = _1445;
                        _1306 = _1447;
                    }
                    uint _1432;
                    uint _1435;
                    uint _1438;
                    bool _1451;
                    if (_1118 ? (_1120 || _1223) : _1223)
                    {
                        _1432 = _1431;
                        _1435 = _1431;
                        _1438 = _1431;
                        _1451 = false;
                    }
                    else
                    {
                        bool _1311 = _1223 ? false : (4u > (4u & _1306));
                        bool _1320 = _1223 ? false : (0u != _1306);
                        bool _1329 = !(0u != ((_449 && (_450 && (_1118 ? (_1120 ? false : _1320) : (_1120 ? (_1119 ? false : _1320) : _1320)))) ? ((_449 && (_450 && (_1118 ? (_1120 ? false : _1311) : (_1120 ? (_1119 ? false : _1311) : _1311)))) ? 1u : 2u) : 0u));
                        uint _1430;
                        uint _1434;
                        uint _1437;
                        bool _1450;
                        if (_1118 ? (_1120 || _1329) : _1329)
                        {
                            _1430 = _1431;
                            _1434 = _1431;
                            _1437 = _1431;
                            _1450 = false;
                        }
                        else
                        {
                            _1430 = _1303;
                            _1434 = _1304;
                            _1437 = _1305;
                            _1450 = true;
                        }
                        _1432 = _1430;
                        _1435 = _1434;
                        _1438 = _1437;
                        _1451 = _1450;
                    }
                    _1389 = _1432;
                    _1390 = _1435;
                    _1391 = _1438;
                    _1429 = _1451;
                }
                if (_1429)
                {
                    heap_RWBuffer_float4(min(asuint(asfloat(table_lists.Load<uint>((_460 >> 2u) * 4 + 0))), 999999u))[_768] = asfloat((((uint(asfloat(_1391)) << 16u) | _1390) | (65535u & _1389)) | 32768u).xxxx;
                }
            }
        }
    }
}

[WaveSize(32)]
[numthreads(32, 1, 1)]
void main(SPIRV_Cross_Input stage_input)
{
    gl_WorkGroupID = stage_input.gl_WorkGroupID;
    gl_LocalInvocationIndex = stage_input.gl_LocalInvocationIndex;
    comp_main();
}
