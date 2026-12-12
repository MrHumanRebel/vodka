
// b0f711280e298008, compute: RTDistantLODLightShadow. Per thread a shadow ray from the pixel towards a light over
// a segment: site 1 against the first structure, site 2 against the second on the lanes site 1 left without a hit;
// sites 3 and 4 the same over another segment along a second direction. A hit gives the index of a record (the
// instance's contribution plus the geometry index) whose bit decides the shadow.
//
// The layer's translation of the console program without a table entry, its walks left in, turned into HLSL
// (dxil-spirv, then SPIRV-Cross) with its bindings restored as the
// translation makes them (README "Bindings": heap views through ResourceDescriptorHeap typed as the translation's
// handles, with this host's view heap clamps, null slot 999999; user data b0 space0, 12 dwords; [WaveSize(32)]
// [numthreads(32, 1, 1)]), with these changes. Every other name is a number of the decompile. Offsets below are of the
// console code's listing.
//
// - Sites 1-4 (`// site N`): the four walks of the console's structure (32-bit form: the top level walked by the
//   whole wave, the bottom level per lane), each with its root load before it (header +48) and the root's test
//   (which skips the walk as a miss), are host ray queries. Structure view 0, t248 space1, is the table s[60:61]
//   +0x40 (root parameter 1, dword 16; the s_load_dwordx4 s[20:23] at 0x1990): sites 1 and 3. Structure view 1,
//   t249 space1, is the table +0x20 (root parameter 1, dword 8; s[52:55] at 0x2758): sites 2 and 4
//   (b0f711280e298008.compute.views).
//
//   | Site | E, X | node tests | runs on | t min (its test) | t max | direction |
//   |---|---|---|---|---|---|---|
//   | 1 | 0x1ab0, 0x2660 | 0x1b08, 0x21b8 | all | v79 (0x2474) | v40 = v32 - v79 | v73-v75 |
//   | 2 | 0x2808, 0x33b0 | 0x2860, 0x2f10 | site 1 left no hit | v32 (0x31cc) | v33 | as site 1 |
//   | 3 | 0x3af8, 0x46a8 | 0x3b50, 0x4208 | the light-record tests pass | v18 (0x44c4) | v79 = v29 - v18 | v73-v75 again |
//   | 4 | 0x4828, 0x53d8 | 0x4880, 0x4f38 | site 3 left no hit | v16 (0x51f4) | v17 | as site 3 |
//
//   The origin is v70, v71, v72 at every site (set at 0x29c-0x2ac); the direction's registers are v73, v74, v75,
//   set again before site 3. Mask 0xc0 at every site (instance +48 above 0x3fffffff).
//   Flags: v15 = 0x204 | v14 (0x19e0), v14 = 32 where v33 != 0 (0x15d8, 0x19bc) else 0xa0, a per-lane value every
//   site reads at its cull (`v_bfe_i32 vX, v15, 4, 2`) and its opacity cull (`v_cndmask_b32 vY, 0x80, 0` & v14):
//   RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH (a commit sets the action 0 and ends the lane's walk) |
//   RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES on every lane, and
//   RAY_FLAG_CULL_NON_OPAQUE (0x80) where v14 has it. TraceRayInline is given v15 itself (_2699: in the
//   translation v33 is 3 & (the word at +0x5f0 of a buffer view ^ the pixel's x ^ its y, the coordinates of
//   the stores; 0x1574-0x1588, 0x15d8); the RayQuery's template
//   flags are the part every lane has. A site has no candidate body: the triangle path commits every triangle the
//   culls keep, opaque or not (0x23f0-0x2418 at site 1), so the Proceed() loop commits every non-opaque
//   candidate it is given (none where 0x80 is set).
//   The stop: the console's walk counts in a register, 0 at E and +1 at each node test, and goes on while the
//   count is below 0xffff, a constant of the code (site 1: 0x1ac0 and 0x21cc count, 0x2594 compares; site 2:
//   0x2818, 0x2f24, 0x32e4; site 3: 0x3b08, 0x421c, 0x45dc; site 4: 0x4838, 0x4f4c, 0x530c). Each Proceed() loop
//   counts in site<N>_count, 0 at the trace and +1 for each candidate before it is committed, and makes the same
//   test; where it fails it ends the query (Abort()) with the committed state as it stands, and leaves. A pass of
//   the console's walk is a node visit and a pass of the loop a candidate, and a ray has at most as many
//   candidates as node visits: the host's stop never ends a ray the console would not have ended, and it may let
//   one go on that the console would have ended.
//   Each ray is traced where it is valid (no NaN among origin and direction, t min <= t max), as the translator's
//   substitution does; elsewhere a miss.
//   What the code after each X reads of what the walk wrote, and what it became:
//   - the committed triangle's pointer (v35 at sites 1 and 2, v19 at 3 and 4; 0 at E): 1 on a hit, 0 on a miss;
//     read as `& 4` and `!= 0` (none, triangle or other node) and as the address of the triangle load below;
//   - the committed instance's pointer (v36, v20; the top-level node pointer at the commit; 0 at E): 1 on a hit,
//     0 on a miss; read as `!= 0` and as the address of the instance loads below;
//   - the loads through them (site 1 0x26e0, 0x2708, 0x2738; site 2 0x3428, 0x344c, 0x3480; site 3 0x4710,
//     0x4738, 0x4768; site 4 0x5438, 0x545c, 0x5490): instance +52 & 0x3fff: CommittedInstanceContributionToHit-
//     GroupIndex(); instance +60, the bottom level's base: 0, only a base of the triangle load; triangle +48 >> 8:
//     CommittedGeometryIndex(). Their address arithmetic goes with them; where the code keeps an address word in a
//     register after site 1 (_5697, _5698), it is formed from the pointers above as the translation forms it;
//   - the iteration count (v39, v37, v36, v35; 0 at E, +1 at each node test): the count of the site's Proceed()
//     loop (below), which the code after X takes past 0xfffe (`65534 < count`) as shadowed;
//   - The committed t (v40, v33, v79, v17) is not read after X.
//   The other registers each walk writes (at site 1 five, at site 2 three, at site 3 two: _5522, _5526-_5529,
//   _8473, _8479, _8480, _12160, _12161) are given their values at E. The code after X reads them only as a later
//   site's walk does, which no longer reads them, and _5522 and _8473 (one register, v5 [I]) also as the value the
//   select at the end discards (_15508 where _15493 is false, the console's v5 outside the exec of its rcp at
//   0x5660): compiled with each of them, and the address words _5697 and _5698, set to other constants, the
//   program differs only in that discarded value. The inverse direction site 2 sets before its E (v77, v78;
//   _5759, _5761) is kept as the translation has it at X.
// - The walks' group-shared stack (_57's walk use) and their LDS meetings go with them: what is left in _57 is the
//   program's own use outside the walks. The program reads no title memory by address: memory_pages (t254) and
//   memory_faults (u253) are not declared (README "Ray tracing": they stay bound), and no memory_copy_* read is left.
// - The stores are the translation's: the two image stores to the texture at table +0xc0 (0x92c and 0x5680).
//
// Not established: the meaning of v33 (which lanes cull non-opaque triangles) and of the light-record tests before
// site 3; how often the console's cap is reached for these rays.

static uint _743;
static bool _16628;

ByteAddressBuffer table_lists : register(t252, space1);
ByteAddressBuffer view_shifts : register(t253, space1);
cbuffer _48_50 : register(b0, space0)
{
    float4 _50_m0[3] : packoffset(c0);
};


// The host top level of structure view 0 (the table at root parameter 1, dword 16; sites 1 and 3).
RaytracingAccelerationStructure scene0 : register(t248, space1);
// The host top level of structure view 1 (the table at root parameter 1, dword 8; sites 2 and 4).
RaytracingAccelerationStructure scene1 : register(t249, space1);

SamplerState _53 : register(s0, space0);

Buffer<float4> heap_Buffer_float4(uint i) { Buffer<float4> r = ResourceDescriptorHeap[i]; return r; }
ByteAddressBuffer heap_ByteAddressBuffer(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }
RWTexture2D<float4> heap_RWTexture2D_float4(uint i) { RWTexture2D<float4> r = ResourceDescriptorHeap[i]; return r; }
Texture2D<float4> heap_Texture2D_float4(uint i) { Texture2D<float4> r = ResourceDescriptorHeap[i]; return r; }

static uint3 gl_WorkGroupID;
static uint gl_LocalInvocationIndex;
struct SPIRV_Cross_Input
{
    uint3 gl_WorkGroupID : SV_GroupID;
    uint gl_LocalInvocationIndex : SV_GroupIndex;
};

groupshared uint _57[640];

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
    uint _70 = WaveReadLaneFirst(gl_LocalInvocationIndex);
    uint _75 = (_70 & 4294967264u) + WaveGetLaneIndex();
    uint4 _85 = asuint(_50_m0[1u]);
    uint _86 = _85.y;
    uint _87 = _85.x;
    uint _95 = min((((_87 + 320u) >> 5u) << 2u), 2147483584u);
    uint _102 = asuint(asfloat(table_lists.Load<uint>((_95 >> 2u) * 4 + 0)));
    uint _103 = min(_102, 999999u);
    uint _115 = asuint(asfloat(view_shifts.Load<uint>((min((min(_102, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
    uint _120 = min((((_86 + 128u) >> 5u) << 2u), 2147483584u);
    uint _125 = asuint(asfloat(table_lists.Load<uint>((_120 >> 2u) * 4 + 0)));
    uint _126 = min(_125, 999999u);
    uint _135 = asuint(asfloat(view_shifts.Load<uint>((min((min(_125, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
    uint _137 = (gl_WorkGroupID.x << 3u) + (_75 % 8u);
    uint _139 = (gl_WorkGroupID.y << 2u) + ((_75 / 8u) % 4u);
    uint _140 = _137 << 1u;
    uint _141 = _139 << 1u;
    uint _142 = 1520u + _115;
    uint _152 = asuint(asfloat(heap_ByteAddressBuffer(_103).Load<uint>((min(((_142 < _115) ? 1520u : _142), 2147483584u) >> 2u) * 4 + 0)));
    uint _153 = 76u + _135;
    float _161 = asfloat(heap_ByteAddressBuffer(_126).Load<uint>((min(((_153 < _135) ? 76u : _153), 2147483584u) >> 2u) * 4 + 0));
    uint _162 = 80u + _135;
    float _170 = asfloat(heap_ByteAddressBuffer(_126).Load<uint>((min(((_162 < _135) ? 80u : _162), 2147483584u) >> 2u) * 4 + 0));
    uint _173 = (_152 & 1u) | _140;
    uint _176 = (((_152 + 1u) >> 1u) & 1u) | _141;
    float _179 = 0.5f + float(_173);
    float _181 = 0.5f + float(_176);
    float _182 = _161 * _179;
    float _184 = _170 * _181;
    uint _195 = _85.z;
    uint4 _199 = asuint(_50_m0[2u]);
    uint _201 = _199.y;
    uint _202 = _199.z;
    if (!((0.0f > _182) || ((1.0f <= _182) || ((0.0f > _184) || (1.0f <= _184)))))
    {
        uint _207 = min((((_86 + 160u) >> 5u) << 2u), 2147483584u);
        uint _213 = min(asuint(asfloat(table_lists.Load<uint>((_207 >> 2u) * 4 + 0))), 999999u);
        uint _217 = 1u | _140;
        uint _218 = 1u | _141;
        uint _223 = min((((_86 + 192u) >> 5u) << 2u), 2147483584u);
        float4 _229 = heap_Texture2D_float4(_213).Load(int3(uint2(_140, _141), 0u));
        float _232 = _229.x;
        uint _233 = asuint(_232);
        float4 _234 = heap_Texture2D_float4(_213).Load(int3(uint2(_217, _141), 0u));
        float _236 = _234.x;
        uint _237 = asuint(_236);
        float4 _238 = heap_Texture2D_float4(_213).Load(int3(uint2(_140, _218), 0u));
        float _240 = _238.x;
        uint _241 = asuint(_240);
        float4 _242 = heap_Texture2D_float4(_213).Load(int3(uint2(_217, _218), 0u));
        float _244 = _242.x;
        uint _245 = asuint(_244);
        bool _246 = _236 > _232;
        uint _247 = _246 ? _237 : _233;
        uint _249 = _233 | _237;
        float _254 = ((_249 & 2147483647u) == 0u) ? asfloat(_249) : min(_232, _236);
        uint _257 = asuint(_254) | _241;
        float _261 = ((_257 & 2147483647u) == 0u) ? asfloat(_257) : min(_254, _240);
        bool _264 = _240 > asfloat(_247);
        uint _266 = asuint(_261) | _245;
        uint _271 = _264 ? _241 : _247;
        float _273 = 1.0f / abs(((_266 & 2147483647u) == 0u) ? asfloat(_266) : min(_261, _244));
        bool _275 = _244 > asfloat(_271);
        float _279 = (-0.0f) - abs(asfloat(_275 ? _245 : _271));
        float _281 = _279 * _273;
        float _282 = _281 + 1.0f;
        float _283 = abs(_282);
        uint _302;
        uint _303;
        uint _304;
        uint _305;
        if (!(0.02500000037252902984619140625f > _283))
        {
            uint _289 = _275 ? 3u : (_264 ? 2u : uint(_246));
            uint _292 = (_289 & 1u) | _140;
            uint _293 = (_289 >> 1u) | _141;
            float _296 = 0.5f + float(_292);
            float _297 = 0.5f + float(_293);
            float _298 = _161 * _296;
            float _300 = _170 * _297;
            _302 = _293;
            _303 = asuint(_298);
            _304 = asuint(_300);
            _305 = _292;
        }
        else
        {
            _302 = _176;
            _303 = asuint(_182);
            _304 = asuint(_184);
            _305 = _173;
        }
        float4 _314 = heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((_207 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_305, _302), 0u));
        float _316 = _314.x;
        uint _328 = asuint(heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_87 + 800u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_305, _302), 0u)).y);
        uint _333 = asuint(asfloat(table_lists.Load<uint>((_120 >> 2u) * 4 + 0)));
        uint _334 = min(_333, 999999u);
        uint _343 = asuint(asfloat(view_shifts.Load<uint>((min((min(_333, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
        uint _344 = 8u + _343;
        uint _352 = 12u + _343;
        uint _361 = 16u + _343;
        uint _370 = 20u + _343;
        uint _379 = 24u + _343;
        uint _388 = 28u + _343;
        uint _397 = 32u + _343;
        uint _406 = 36u + _343;
        uint _415 = 40u + _343;
        uint _424 = 44u + _343;
        uint _433 = 48u + _343;
        float _442 = asfloat(_304);
        float _443 = _442 * (-2.0f);
        float _445 = _443 + 1.0f;
        float _446 = asfloat(_303);
        float _447 = _446 * 2.0f;
        float _449 = _447 + (-1.0f);
        float _451 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_352 < _343) ? 12u : _352), 2147483584u) >> 2u) * 4 + 0)) + 1.0f;
        float _452 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_397 < _343) ? 32u : _397), 2147483584u) >> 2u) * 4 + 0)) * _445;
        float _453 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_388 < _343) ? 28u : _388), 2147483584u) >> 2u) * 4 + 0)) * _449;
        float _454 = _453 + _452;
        float _455 = _451 - _316;
        float _461 = 1.0f / _455;
        float _465 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_370 < _343) ? 20u : _370), 2147483584u) >> 2u) * 4 + 0)) * _445;
        float _466 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_424 < _343) ? 44u : _424), 2147483584u) >> 2u) * 4 + 0)) * _445;
        float _468 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_406 < _343) ? 36u : _406), 2147483584u) >> 2u) * 4 + 0)) + _454;
        float _469 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_361 < _343) ? 16u : _361), 2147483584u) >> 2u) * 4 + 0)) * _449;
        float _470 = _469 + _465;
        float _471 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_344 < _343) ? 8u : _344), 2147483584u) >> 2u) * 4 + 0)) * _461;
        float _472 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_415 < _343) ? 40u : _415), 2147483584u) >> 2u) * 4 + 0)) * _449;
        float _473 = _472 + _466;
        float _474 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_379 < _343) ? 24u : _379), 2147483584u) >> 2u) * 4 + 0)) + _470;
        float _477 = (-0.0f) - _471;
        float _478 = ((1u == (3u & _328)) || ((2u == (7u & _328)) || (1u == (1u & (_328 >> 6u))))) ? _477 : _471;
        float _480 = asfloat(heap_ByteAddressBuffer(_334).Load<uint>((min(((_433 < _343) ? 48u : _433), 2147483584u) >> 2u) * 4 + 0)) + _473;
        float _481 = abs(_478);
        float _482 = _481 * _468;
        float _483 = _482 + 0.0f;
        float _484 = _481 * _474;
        float _485 = _484 + 0.0f;
        float _486 = _481 * _480;
        float _487 = _486 + 0.0f;
        float _488 = _483 * _483;
        float _489 = _485 * _485;
        float _490 = _489 + _488;
        float _491 = _487 * _487;
        float _492 = _491 + _490;
        float _493 = sqrt(_492);
        uint _537;
        if (0.0f != _316)
        {
            uint _505 = asuint(asfloat(table_lists.Load<uint>((min((((_87 + 2240u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _508 = (_505 >> 31u) != 0u;
            uint _513 = min((_508 ? 606783u : _505), 999999u);
            uint _517 = min(((_508 ? (_505 << 4u) : 0u) + 128u), 2147483584u) >> 2u;
            float2 _525 = asfloat(uint2(heap_ByteAddressBuffer(_513).Load<uint>(_517 * 4 + 0), heap_ByteAddressBuffer(_513).Load<uint>((_517 + 1u) * 4 + 0)));
            _537 = ((1u == (1u & (_328 >> 3u))) || ((_525.x > _493) || (_525.y < _493))) ? 4294967295u : 0u;
        }
        else
        {
            _537 = 4294967295u;
        }
        bool _538 = 4294967295u == _537;
        uint _15517;
        bool _16414;
        if (countbits(WaveActiveBallot(!_538).x) != 0u)
        {
            float4 _557 = heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_87 + 960u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_305, _302), 0u));
            float _559 = _557.w;
            float _565 = 255.0f * _559;
            uint _569 = uint((_559 == 0.0f) ? 0.0f : _565);
            uint _570 = 31u & _569;
            uint _631;
            if (0u != _570)
            {
                uint _17005;
                if (1u != _570)
                {
                    uint _17004;
                    if (2u != _570)
                    {
                        uint _17003;
                        if (3u != _570)
                        {
                            uint _17002;
                            if (4u != _570)
                            {
                                uint _17001;
                                if (5u != _570)
                                {
                                    uint _17000;
                                    if (6u != _570)
                                    {
                                        uint _16999;
                                        if (7u != _570)
                                        {
                                            uint _16998;
                                            if (8u != _570)
                                            {
                                                uint _16997;
                                                if (9u != _570)
                                                {
                                                    uint _16996;
                                                    if (10u != _570)
                                                    {
                                                        uint _16995;
                                                        if (11u != _570)
                                                        {
                                                            uint _16994;
                                                            if (12u != _570)
                                                            {
                                                                uint _16993;
                                                                if (28u != _570)
                                                                {
                                                                    uint _16992;
                                                                    if (29u != _570)
                                                                    {
                                                                        uint _16991;
                                                                        if (13u != _570)
                                                                        {
                                                                            uint _16990;
                                                                            if (14u != _570)
                                                                            {
                                                                                uint _16989;
                                                                                if (15u != _570)
                                                                                {
                                                                                    uint _16988;
                                                                                    if (16u != _570)
                                                                                    {
                                                                                        uint _16987;
                                                                                        if (17u != _570)
                                                                                        {
                                                                                            uint _16986;
                                                                                            if (18u != _570)
                                                                                            {
                                                                                                uint _16985;
                                                                                                if (19u != _570)
                                                                                                {
                                                                                                    uint _16984;
                                                                                                    if (20u != _570)
                                                                                                    {
                                                                                                        uint _16983;
                                                                                                        if (21u != _570)
                                                                                                        {
                                                                                                            uint _16982;
                                                                                                            if (22u != _570)
                                                                                                            {
                                                                                                                uint _16981;
                                                                                                                if (23u != _570)
                                                                                                                {
                                                                                                                    bool _610 = 24u != _570;
                                                                                                                    bool _614 = 25u != _570;
                                                                                                                    bool _618 = _610 && _614;
                                                                                                                    _16981 = _618 ? ((_610 && (_614 && (26u != _570))) ? (_618 ? ((_610 && (_614 && (27u == _570))) ? 135184u : 0u) : _569) : 135168u) : (_610 ? 33280u : 32832u);
                                                                                                                }
                                                                                                                else
                                                                                                                {
                                                                                                                    _16981 = 576u;
                                                                                                                }
                                                                                                                _16982 = _16981;
                                                                                                            }
                                                                                                            else
                                                                                                            {
                                                                                                                _16982 = 1570u;
                                                                                                            }
                                                                                                            _16983 = _16982;
                                                                                                        }
                                                                                                        else
                                                                                                        {
                                                                                                            _16983 = 1058u;
                                                                                                        }
                                                                                                        _16984 = _16983;
                                                                                                    }
                                                                                                    else
                                                                                                    {
                                                                                                        _16984 = 10u;
                                                                                                    }
                                                                                                    _16985 = _16984;
                                                                                                }
                                                                                                else
                                                                                                {
                                                                                                    _16985 = 44u;
                                                                                                }
                                                                                                _16986 = _16985;
                                                                                            }
                                                                                            else
                                                                                            {
                                                                                                _16986 = 12u;
                                                                                            }
                                                                                            _16987 = _16986;
                                                                                        }
                                                                                        else
                                                                                        {
                                                                                            _16987 = 4097u;
                                                                                        }
                                                                                        _16988 = _16987;
                                                                                    }
                                                                                    else
                                                                                    {
                                                                                        _16988 = 3u;
                                                                                    }
                                                                                    _16989 = _16988;
                                                                                }
                                                                                else
                                                                                {
                                                                                    _16989 = 98305u;
                                                                                }
                                                                                _16990 = _16989;
                                                                            }
                                                                            else
                                                                            {
                                                                                _16990 = 32769u;
                                                                            }
                                                                            _16991 = _16990;
                                                                        }
                                                                        else
                                                                        {
                                                                            _16991 = 5u;
                                                                        }
                                                                        _16992 = _16991;
                                                                    }
                                                                    else
                                                                    {
                                                                        _16992 = 8224u;
                                                                    }
                                                                    _16993 = _16992;
                                                                }
                                                                else
                                                                {
                                                                    _16993 = 262144u;
                                                                }
                                                                _16994 = _16993;
                                                            }
                                                            else
                                                            {
                                                                _16994 = 98304u;
                                                            }
                                                            _16995 = _16994;
                                                        }
                                                        else
                                                        {
                                                            _16995 = 32768u;
                                                        }
                                                        _16996 = _16995;
                                                    }
                                                    else
                                                    {
                                                        _16996 = 16384u;
                                                    }
                                                    _16997 = _16996;
                                                }
                                                else
                                                {
                                                    _16997 = 512u;
                                                }
                                                _16998 = _16997;
                                            }
                                            else
                                            {
                                                _16998 = 4096u;
                                            }
                                            _16999 = _16998;
                                        }
                                        else
                                        {
                                            _16999 = 8u;
                                        }
                                        _17000 = _16999;
                                    }
                                    else
                                    {
                                        _17000 = 128u;
                                    }
                                    _17001 = _17000;
                                }
                                else
                                {
                                    _17001 = 16u;
                                }
                                _17002 = _17001;
                            }
                            else
                            {
                                _17002 = 64u;
                            }
                            _17003 = _17002;
                        }
                        else
                        {
                            _17003 = 2u;
                        }
                        _17004 = _17003;
                    }
                    else
                    {
                        _17004 = 4u;
                    }
                    _17005 = _17004;
                }
                else
                {
                    _17005 = 1u;
                }
                _631 = _17005;
            }
            else
            {
                _631 = 0u;
            }
            uint _714;
            if (0u == (128u & _631))
            {
                uint _648 = 9216u & _631;
                bool _650 = 0u == _648;
                uint _706;
                uint _707;
                if (_650)
                {
                    uint _651 = 5u & _631;
                    uint _16976;
                    uint _16978;
                    if (5u != _651)
                    {
                        uint _653 = 32769u & _631;
                        uint _16975;
                        uint _16977;
                        if ((32769u == _653) || ((3u == (3u & _631)) || (4097u == (4097u & _631))))
                        {
                            _16975 = _631;
                            _16977 = _653;
                        }
                        else
                        {
                            float4 _669 = heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_87 + 1088u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_305, _302), 0u));
                            float _671 = _669.w;
                            bool _674 = 12u == (12u & _631);
                            uint _678;
                            if (_674)
                            {
                                _678 = (0.0f < _671) ? (16u | _631) : _631;
                            }
                            else
                            {
                                _678 = asuint(_671);
                            }
                            uint _703;
                            if (_674)
                            {
                                _703 = _678;
                            }
                            else
                            {
                                bool _680 = 10u == (10u & _631);
                                uint _685;
                                if (_680)
                                {
                                    _685 = (0.0f < asfloat(_678)) ? (16u | _631) : _631;
                                }
                                else
                                {
                                    _685 = _678;
                                }
                                uint _16980;
                                if (_680)
                                {
                                    _16980 = _685;
                                }
                                else
                                {
                                    bool _689 = 32832u != (32832u & _631);
                                    bool _690 = 0u == (21009u & _631);
                                    uint _16979;
                                    if (_689 ? (!_690) : true)
                                    {
                                        _16979 = _631;
                                    }
                                    else
                                    {
                                        _16979 = (_689 && (_690 && ((0.0f < asfloat(_685)) && (0u != _631)))) ? (16u | _631) : _631;
                                    }
                                    _16980 = _16979;
                                }
                                _703 = _16980;
                            }
                            _16975 = _703;
                            _16977 = _703;
                        }
                        _16976 = _16975;
                        _16978 = _16977;
                    }
                    else
                    {
                        _16976 = _631;
                        _16978 = _651;
                    }
                    _706 = _16976;
                    _707 = _16978;
                }
                else
                {
                    _706 = _631;
                    _707 = _648;
                }
                bool _708 = !_650;
                _714 = _708 ? (((_708 ? (_706 >> 9u) : _707) & 16u) | _706) : _706;
            }
            else
            {
                _714 = _631;
            }
            bool _721 = 0u == (16u & _714);
            float _722 = WaveActiveMin(_493);
            float _723 = WaveActiveMax(_493);
            uint _727 = min((((_87 + 2240u) >> 5u) << 2u), 2147483584u);
            uint _732 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
            bool _734 = (_732 >> 31u) != 0u;
            uint _738 = min((_734 ? 606783u : _732), 999999u);
            uint _750 = asuint(asfloat(uint4(_743, _743, _743, heap_ByteAddressBuffer(_738).Load<uint>(((min(((_734 ? (_732 << 4u) : 0u) + 48u), 2147483584u) >> 2u) + 3u) * 4 + 0))).w);
            uint _757 = countbits((WaveGetLaneIndex() >= 32u) ? 4294967295u : ((1u << (WaveGetLaneIndex() & 31u)) - 1u));
            uint _848;
            bool _16418;
            bool _17010;
            if (_750 > _757)
            {
                uint _763 = min((((_86 + 96u) >> 5u) << 2u), 2147483584u);
                float _766 = float(gl_WorkGroupID.y << 3u);
                float _767 = float(gl_WorkGroupID.x << 4u);
                float _768 = 8.0f + _766;
                float _770 = 16.0f + _767;
                uint _777;
                uint _775;
                bool _16420;
                bool _17009;
                uint _772 = 0u;
                uint _774 = 0u;
                uint _776 = _757;
                bool _810;
                bool _814;
                uint _816;
                for (;;)
                {
                    uint _778 = _776 << 1u;
                    uint _785 = min(asuint(asfloat(table_lists.Load<uint>((_763 >> 2u) * 4 + 0))), 999999u);
                    float4 _791 = heap_Buffer_float4(_785).Load(min(_778, 134217727u));
                    float4 _796 = heap_Buffer_float4(_785).Load(min((1u | _778), 134217727u));
                    _810 = (_791.x < _770) && ((_791.y < _768) && ((_723 > _791.z) && ((_796.x > _767) && ((_796.y > _766) && (_722 < _796.z)))));
                    _814 = countbits(WaveActiveBallot(_810).x) != 0u;
                    _816 = WaveActiveBallot(true).x;
                    if (_814)
                    {
                        uint _822 = (WaveGetLaneIndex() >= 32u) ? 4294967295u : ((1u << (WaveGetLaneIndex() & 31u)) - 1u);
                        uint4 _825 = WaveActiveBallot(_810);
                        uint _826 = _825.x;
                        uint _829 = (firstbitlow(_816) == countbits(_822)) ? countbits(_826) : 0u;
                        uint _830 = WaveReadLaneFirst(_774);
                        uint _836 = _810 ? (_830 + (_810 ? countbits(_826 & _822) : _829)) : _829;
                        if (_810)
                        {
                            _57[(_810 ? ((_810 ? ((127u < _836) ? 127u : _836) : _829) << 2u) : _829) >> 2u] = _776;
                        }
                        _775 = _829 + _774;
                    }
                    else
                    {
                        _775 = _774;
                    }
                    _777 = 32u + _776;
                    if (_750 <= _777)
                    {
                        _17009 = false;
                        _16420 = true;
                        break;
                    }
                    else
                    {
                        uint _773 = _772 + 1u;
                        if (_773 < 4096u)
                        {
                            _772 = _773;
                            _774 = _775;
                            _776 = _777;
                            continue;
                        }
                        else
                        {
                            _17009 = true;
                            _16420 = false;
                            break;
                        }
                    }
                }
                uint _16974;
                bool _17031;
                if (_16420)
                {
                    _16974 = _775;
                    _17031 = true;
                }
                else
                {
                    _16974 = _743;
                    _17031 = false;
                }
                _848 = _16974;
                _17010 = _17009;
                _16418 = _17031;
            }
            else
            {
                _848 = 0u;
                _17010 = false;
                _16418 = true;
            }
            bool _16416;
            uint _16571;
            bool _17008;
            if (_16418)
            {
                uint _849 = WaveReadLaneFirst(_848);
                bool _850 = _849 == 0u;
                if (!(_538 ? false : (!_850)))
                {
                    heap_RWTexture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((_223 >> 2u) * 4 + 0))), 999999u))[uint2(_137, _139)] = 1.0f.xxxx;
                }
                uint _16570;
                bool _17007;
                bool _17030;
                if (_538 || _850)
                {
                    _16570 = _743;
                    _17007 = false;
                    _17030 = _17010;
                }
                else
                {
                    uint _876 = min(asuint(asfloat(table_lists.Load<uint>((min((((_87 + 1664u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u);
                    uint _879 = 1u + _305;
                    uint _880 = 1u + _302;
                    uint _888 = min(((_86 >> 5u) << 2u), 2147483584u);
                    float4 _889 = heap_Texture2D_float4(_876).Load(int3(uint2(_305, _302), 0u));
                    float _891 = _889.y;
                    float _892 = _889.z;
                    float _893 = _889.w;
                    float4 _894 = heap_Texture2D_float4(_876).Load(int3(uint2(_879, _302), 0u));
                    float _896 = _894.y;
                    float _897 = _894.z;
                    float _898 = _894.w;
                    float4 _899 = heap_Texture2D_float4(_876).Load(int3(uint2(_305, _880), 0u));
                    float _901 = _899.y;
                    float _902 = _899.z;
                    float _903 = _899.w;
                    float4 _904 = heap_Texture2D_float4(_876).Load(int3(uint2(_879, _880), 0u));
                    float _906 = _904.y;
                    float _907 = _904.z;
                    float _908 = _904.w;
                    float4 _909 = heap_Texture2D_float4(_876).Load(int3(uint2(2u + _305, _302), 0u));
                    float _911 = _909.y;
                    float _912 = _909.z;
                    float _913 = _909.w;
                    float4 _914 = heap_Texture2D_float4(_876).Load(int3(uint2(4294967294u + _305, _302), 0u));
                    float _916 = _914.y;
                    float _917 = _914.z;
                    float _918 = _914.w;
                    float4 _919 = heap_Texture2D_float4(_876).Load(int3(uint2(_305, 4294967294u + _302), 0u));
                    float _921 = _919.y;
                    float _922 = _919.z;
                    float _923 = _919.w;
                    float4 _924 = heap_Texture2D_float4(_876).Load(int3(uint2(_305, 2u + _302), 0u));
                    float _926 = _924.y;
                    float _927 = _924.z;
                    float _928 = _924.w;
                    float _929 = 255.0f * _891;
                    float _932 = 255.0f * _892;
                    float _935 = 255.0f * _896;
                    float _938 = 255.0f * _893;
                    float _941 = 255.0f * _897;
                    float _946 = 255.0f * _901;
                    float _949 = 255.0f * _902;
                    float _952 = 255.0f * _898;
                    uint _957 = (uint((_892 == 0.0f) ? 0.0f : _932) << 8u) | uint((_891 == 0.0f) ? 0.0f : _929);
                    float _960 = 255.0f * _906;
                    float _963 = 255.0f * _903;
                    float _966 = 255.0f * _907;
                    uint _970 = (uint((_897 == 0.0f) ? 0.0f : _941) << 8u) | uint((_896 == 0.0f) ? 0.0f : _935);
                    uint _985 = (uint((_902 == 0.0f) ? 0.0f : _949) << 8u) | uint((_901 == 0.0f) ? 0.0f : _946);
                    float _986 = 255.0f * _908;
                    uint _997 = (uint((_907 == 0.0f) ? 0.0f : _966) << 8u) | uint((_906 == 0.0f) ? 0.0f : _960);
                    float _1002 = mad(0.0004884005174972116947174072265625f, float(4095u & _957), -1.0f);
                    float _1011 = mad(0.0004884005174972116947174072265625f, float(4095u & _970), -1.0f);
                    float _1012 = mad(0.0004884005174972116947174072265625f, float((((uint((_893 == 0.0f) ? 0.0f : _938) << 16u) | _957) >> 12u) & 4095u), -1.0f);
                    float _1014 = 1.0f - abs(_1002);
                    float _1019 = mad(0.0004884005174972116947174072265625f, float(4095u & _985), -1.0f);
                    float _1021 = _1014 - abs(_1012);
                    float _1022 = mad(0.0004884005174972116947174072265625f, float((((uint((_898 == 0.0f) ? 0.0f : _952) << 16u) | _970) >> 12u) & 4095u), -1.0f);
                    float _1024 = 1.0f - abs(_1011);
                    float _1026 = mad(0.0004884005174972116947174072265625f, float(4095u & _997), -1.0f);
                    float _1028 = 1.0f - abs(_1019);
                    float _1029 = mad(0.0004884005174972116947174072265625f, float((((uint((_903 == 0.0f) ? 0.0f : _963) << 16u) | _985) >> 12u) & 4095u), -1.0f);
                    float _1031 = _1024 - abs(_1022);
                    float _1032 = (-0.0f) - _1021;
                    float _1038 = clamp(((asuint(_1032) & 2147483647u) == 0u) ? _1032 : max(_1032, _1032), 0.0f, 1.0f);
                    float _1040 = 255.0f * _916;
                    float _1043 = 255.0f * _917;
                    float _1046 = 255.0f * _911;
                    float _1049 = 255.0f * _912;
                    float _1052 = (-0.0f) - _1038;
                    float _1055 = _1028 - abs(_1029);
                    float _1058 = 1.0f - abs(_1026);
                    float _1059 = mad(0.0004884005174972116947174072265625f, float((((uint((_908 == 0.0f) ? 0.0f : _986) << 16u) | _997) >> 12u) & 4095u), -1.0f);
                    float _1060 = (-0.0f) - _1031;
                    float _1066 = clamp(((asuint(_1060) & 2147483647u) == 0u) ? _1060 : max(_1060, _1060), 0.0f, 1.0f);
                    float _1068 = 255.0f * _926;
                    float _1071 = 255.0f * _927;
                    float _1074 = 255.0f * _913;
                    float _1078 = (-0.0f) - _1066;
                    float _1080 = 255.0f * _921;
                    float _1083 = 255.0f * _922;
                    float _1086 = 255.0f * _918;
                    float _1094 = _1058 - abs(_1059);
                    float _1095 = (-0.0f) - _1055;
                    float _1101 = clamp(((asuint(_1095) & 2147483647u) == 0u) ? _1095 : max(_1095, _1095), 0.0f, 1.0f);
                    float _1102 = ((0.0f <= _1012) ? _1052 : _1038) + _1012;
                    float _1105 = 255.0f * _928;
                    uint _1109 = (uint((_917 == 0.0f) ? 0.0f : _1043) << 8u) | uint((_916 == 0.0f) ? 0.0f : _1040);
                    uint _1111 = (uint((_912 == 0.0f) ? 0.0f : _1049) << 8u) | uint((_911 == 0.0f) ? 0.0f : _1046);
                    float _1116 = (-0.0f) - _1101;
                    float _1119 = ((0.0f <= _1002) ? _1052 : _1038) + _1002;
                    float _1120 = _1102 * _1102;
                    bool _1121 = _1102 == 0.0f;
                    float _1123 = 255.0f * _923;
                    float _1128 = (-0.0f) - _1094;
                    float _1134 = clamp(((asuint(_1128) & 2147483647u) == 0u) ? _1128 : max(_1128, _1128), 0.0f, 1.0f);
                    float _1135 = ((0.0f <= _1022) ? _1078 : _1066) + _1022;
                    uint _1146 = (uint((_927 == 0.0f) ? 0.0f : _1071) << 8u) | uint((_926 == 0.0f) ? 0.0f : _1068);
                    uint _1148 = (uint((_922 == 0.0f) ? 0.0f : _1083) << 8u) | uint((_921 == 0.0f) ? 0.0f : _1080);
                    float _1152 = (-0.0f) - _1134;
                    float _1154 = ((0.0f <= _1011) ? _1078 : _1066) + _1011;
                    float _1155 = _1135 * _1135;
                    float _1159 = ((0.0f <= _1029) ? _1116 : _1101) + _1029;
                    float _1175 = ((0.0f <= _1059) ? _1152 : _1134) + _1059;
                    float _1176 = ((0.0f <= _1019) ? _1116 : _1101) + _1019;
                    float _1177 = _1159 * _1159;
                    float _1180 = rsqrt(mad(_1021, _1021, mad(_1119, _1119, _1121 ? 0.0f : _1120)));
                    float _1187 = mad(0.0004884005174972116947174072265625f, float(4095u & _1111), -1.0f);
                    float _1189 = mad(0.0004884005174972116947174072265625f, float(4095u & _1109), -1.0f);
                    float _1192 = ((0.0f <= _1026) ? _1152 : _1134) + _1026;
                    float _1193 = _1175 * _1175;
                    float _1199 = mad(0.0004884005174972116947174072265625f, float(4095u & _1148), -1.0f);
                    float _1202 = mad(0.0004884005174972116947174072265625f, float(4095u & _1146), -1.0f);
                    float _1203 = mad(0.0004884005174972116947174072265625f, float((((uint((_918 == 0.0f) ? 0.0f : _1086) << 16u) | _1109) >> 12u) & 4095u), -1.0f);
                    float _1205 = 1.0f - abs(_1189);
                    float _1206 = mad(0.0004884005174972116947174072265625f, float((((uint((_913 == 0.0f) ? 0.0f : _1074) << 16u) | _1111) >> 12u) & 4095u), -1.0f);
                    float _1208 = 1.0f - abs(_1187);
                    float _1209 = rsqrt(mad(_1031, _1031, mad(_1154, _1154, (_1135 == 0.0f) ? 0.0f : _1155)));
                    float _1211 = _1102 * _1180;
                    bool _1212 = _1180 == 0.0f;
                    float _1216 = _1205 - abs(_1203);
                    float _1218 = _1208 - abs(_1206);
                    float _1220 = 1.0f - abs(_1202);
                    float _1221 = mad(0.0004884005174972116947174072265625f, float((((uint((_928 == 0.0f) ? 0.0f : _1105) << 16u) | _1146) >> 12u) & 4095u), -1.0f);
                    float _1223 = 1.0f - abs(_1199);
                    float _1224 = mad(0.0004884005174972116947174072265625f, float((((uint((_923 == 0.0f) ? 0.0f : _1123) << 16u) | _1148) >> 12u) & 4095u), -1.0f);
                    float _1226 = rsqrt(mad(_1055, _1055, mad(_1176, _1176, (_1159 == 0.0f) ? 0.0f : _1177)));
                    float _1228 = _1119 * _1180;
                    float _1233 = _1220 - abs(_1221);
                    float _1235 = _1223 - abs(_1224);
                    float _1236 = (-0.0f) - _1216;
                    float _1242 = clamp(((asuint(_1236) & 2147483647u) == 0u) ? _1236 : max(_1236, _1236), 0.0f, 1.0f);
                    float _1244 = (-0.0f) - _1218;
                    float _1250 = clamp(((asuint(_1244) & 2147483647u) == 0u) ? _1244 : max(_1244, _1244), 0.0f, 1.0f);
                    float _1253 = rsqrt(mad(_1094, _1094, mad(_1192, _1192, (_1175 == 0.0f) ? 0.0f : _1193)));
                    float _1255 = (-0.0f) - _1242;
                    float _1257 = _1180 * _1021;
                    float _1261 = (-0.0f) - _1250;
                    float _1266 = (-0.0f) - _1233;
                    float _1272 = clamp(((asuint(_1266) & 2147483647u) == 0u) ? _1266 : max(_1266, _1266), 0.0f, 1.0f);
                    float _1274 = (-0.0f) - _1235;
                    float _1280 = clamp(((asuint(_1274) & 2147483647u) == 0u) ? _1274 : max(_1274, _1274), 0.0f, 1.0f);
                    float _1284 = (-0.0f) - _1272;
                    float _1288 = (-0.0f) - _1280;
                    float _1291 = ((0.0f <= _1206) ? _1261 : _1250) + _1206;
                    uint _1292 = asuint(_1291);
                    float _1294 = ((0.0f <= _1203) ? _1255 : _1242) + _1203;
                    float _1295 = mad(_1175, _1253, mad(_1159, _1226, mad(_1135, _1209, (_1121 || _1212) ? 0.0f : _1211)));
                    float _1299 = ((0.0f <= _1224) ? _1288 : _1280) + _1224;
                    float _1300 = ((0.0f <= _1221) ? _1284 : _1272) + _1221;
                    float _1301 = ((0.0f <= _1187) ? _1261 : _1250) + _1187;
                    float _1302 = _1291 * _1291;
                    bool _1303 = _1291 == 0.0f;
                    float _1305 = mad(_1192, _1253, mad(_1176, _1226, mad(_1154, _1209, ((_1119 == 0.0f) || _1212) ? 0.0f : _1228)));
                    float _1306 = _1295 * _1295;
                    bool _1307 = _1295 == 0.0f;
                    float _1309 = ((0.0f <= _1189) ? _1255 : _1242) + _1189;
                    float _1310 = _1294 * _1294;
                    bool _1311 = _1294 == 0.0f;
                    float _1314 = ((0.0f <= _1202) ? _1284 : _1272) + _1202;
                    float _1315 = ((0.0f <= _1199) ? _1288 : _1280) + _1199;
                    float _1316 = _1300 * _1300;
                    bool _1317 = _1300 == 0.0f;
                    float _1320 = _1299 * _1299;
                    bool _1321 = _1299 == 0.0f;
                    float _1323 = mad(_1253, _1094, mad(_1226, _1055, mad(_1209, _1031, (_1212 || (_1021 == 0.0f)) ? 0.0f : _1257)));
                    float _1331 = rsqrt(mad(_1216, _1216, mad(_1309, _1309, _1311 ? 0.0f : _1310)));
                    float _1333 = rsqrt(mad(_1218, _1218, mad(_1301, _1301, _1303 ? 0.0f : _1302)));
                    float _1334 = rsqrt(mad(_1323, _1323, mad(_1305, _1305, _1307 ? 0.0f : _1306)));
                    float _1335 = _1294 * _1331;
                    bool _1336 = _1331 == 0.0f;
                    float _1338 = (_1311 || _1336) ? 0.0f : _1335;
                    float _1339 = _1309 * _1331;
                    float _1343 = _1331 * _1216;
                    float _1347 = rsqrt(mad(_1235, _1235, mad(_1315, _1315, _1321 ? 0.0f : _1320)));
                    float _1348 = _1291 * _1333;
                    bool _1349 = _1333 == 0.0f;
                    float _1351 = (_1303 || _1349) ? 0.0f : _1348;
                    float _1352 = _1301 * _1333;
                    float _1356 = rsqrt(mad(_1233, _1233, mad(_1314, _1314, _1317 ? 0.0f : _1316)));
                    float _1357 = _1334 * _1295;
                    bool _1358 = _1334 == 0.0f;
                    float _1360 = (_1358 || _1307) ? 0.0f : _1357;
                    float _1361 = _1334 * _1305;
                    float _1364 = (_1358 || (_1305 == 0.0f)) ? 0.0f : _1361;
                    float _1365 = _1334 * _1323;
                    float _1368 = (_1358 || (_1323 == 0.0f)) ? 0.0f : _1365;
                    float _1369 = _1299 * _1347;
                    bool _1370 = _1347 == 0.0f;
                    float _1372 = (_1321 || _1370) ? 0.0f : _1369;
                    float _1373 = _1360 * _1338;
                    bool _1374 = _1360 == 0.0f;
                    float _1378 = _1360 * _1351;
                    float _1382 = _1333 * _1218;
                    float _1386 = _1315 * _1347;
                    float _1390 = _1300 * _1356;
                    bool _1391 = _1356 == 0.0f;
                    float _1393 = (_1317 || _1391) ? 0.0f : _1390;
                    float _1394 = _1360 * _1372;
                    float _1400 = _1314 * _1356;
                    float _1404 = _1360 * _1393;
                    float _1408 = _1347 * _1235;
                    float _1413 = mad(_1368, (_1336 || (_1216 == 0.0f)) ? 0.0f : _1343, mad(_1364, ((_1309 == 0.0f) || _1336) ? 0.0f : _1339, (_1374 || (_1338 == 0.0f)) ? 0.0f : _1373));
                    float _1415 = mad(_1368, (_1349 || (_1218 == 0.0f)) ? 0.0f : _1382, mad(_1364, ((_1301 == 0.0f) || _1349) ? 0.0f : _1352, (_1374 || (_1351 == 0.0f)) ? 0.0f : _1378));
                    float _1417 = _1356 * _1233;
                    float _1422 = mad(_1368, (_1370 || (_1235 == 0.0f)) ? 0.0f : _1408, mad(_1364, ((_1315 == 0.0f) || _1370) ? 0.0f : _1386, (_1374 || (_1372 == 0.0f)) ? 0.0f : _1394));
                    uint _1425 = asuint(_1413) | 1065353216u;
                    float _1430 = ((_1425 & 2147483647u) == 0u) ? asfloat(_1425) : min(_1413, 1.0f);
                    uint _1433 = asuint(_1430) | asuint(_1415);
                    float _1437 = ((_1433 & 2147483647u) == 0u) ? asfloat(_1433) : min(_1430, _1415);
                    float _1439 = mad(_1368, (_1391 || (_1233 == 0.0f)) ? 0.0f : _1417, mad(_1364, ((_1314 == 0.0f) || _1391) ? 0.0f : _1400, (_1374 || (_1393 == 0.0f)) ? 0.0f : _1404));
                    uint _1442 = asuint(_1437) | asuint(_1422);
                    float _1446 = ((_1442 & 2147483647u) == 0u) ? asfloat(_1442) : min(_1437, _1422);
                    uint _1449 = asuint(_1446) | asuint(_1439);
                    float _1453 = ((_1449 & 2147483647u) == 0u) ? asfloat(_1449) : min(_1446, _1439);
                    float _1454 = abs(_1453);
                    float _1458 = 1.0f - _1454;
                    float _1462 = sqrt(_1458);
                    float _1463 = mad(_1454, mad(_1454, mad(_1454, -0.0187292993068695068359375f, 0.074261002242565155029296875f), -0.212114393711090087890625f), 1.570728778839111328125f);
                    float _1465 = (-0.0f) - _1462;
                    float _1469 = _1462 * _1463;
                    uint _1471 = (!(0.0f <= _1453)) ? asuint(mad(_1465, _1463, 3.1415927410125732421875f)) : asuint(_1469);
                    uint _1477;
                    uint _1480;
                    uint _1482;
                    uint _1484;
                    uint _1486;
                    uint _2022;
                    uint _2023;
                    uint _2016;
                    uint _2017;
                    uint _2018;
                    uint _2019;
                    uint _1472 = 0u;
                    uint _1474 = 0u;
                    uint _1476 = 0u;
                    uint _1478 = 953267991u;
                    uint _1481 = 953267991u;
                    uint _1483 = 4294967295u;
                    uint _1485 = 4294967295u;
                    uint _1487 = 1u;
                    uint _1489 = 0u;
                    uint _1494;
                    uint _1496;
                    float _1547;
                    float _1567;
                    float _1576;
                    float _1585;
                    float _1603;
                    float _1612;
                    float _1621;
                    float _1630;
                    float _1631;
                    float _1632;
                    float _1633;
                    bool _1639;
                    bool _1642;
                    float _1657;
                    float _1658;
                    float _1662;
                    float _1666;
                    float _1672;
                    float _1675;
                    float _1679;
                    bool _1681;
                    for (;;)
                    {
                        _1494 = _57[(_1474 << 2u) >> 2u];
                        _1496 = WaveReadLaneFirst(_1494) * 92u;
                        uint _1502 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                        uint _1503 = min(_1502, 999999u);
                        uint _1512 = asuint(asfloat(view_shifts.Load<uint>((min((min(_1502, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                        uint _1513 = _1496 + _1512;
                        uint _1521 = _1496 + 4u;
                        uint _1522 = _1521 + _1512;
                        uint _1530 = _1496 + 8u;
                        uint _1531 = _1530 + _1512;
                        uint _1539 = _1496 + 12u;
                        uint _1540 = _1539 + _1512;
                        _1547 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1540 < _1512) ? _1539 : _1540), 2147483584u) >> 2u) * 4 + 0));
                        uint _1548 = _1496 + 56u;
                        uint _1550 = _1496 + 16u;
                        uint _1551 = _1496 + 80u;
                        uint _1552 = _1548 + _1512;
                        float _1559 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1552 < _1512) ? _1548 : _1552), 2147483584u) >> 2u) * 4 + 0));
                        uint _1560 = _1550 + _1512;
                        _1567 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1560 < _1512) ? _1550 : _1560), 2147483584u) >> 2u) * 4 + 0));
                        uint _1568 = _1550 + 4u;
                        uint _1569 = _1568 + _1512;
                        _1576 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1569 < _1512) ? _1568 : _1569), 2147483584u) >> 2u) * 4 + 0));
                        uint _1577 = _1550 + 8u;
                        uint _1578 = _1577 + _1512;
                        _1585 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1578 < _1512) ? _1577 : _1578), 2147483584u) >> 2u) * 4 + 0));
                        uint _1586 = _1551 + _1512;
                        uint _1594 = asuint(asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1586 < _1512) ? _1551 : _1586), 2147483584u) >> 2u) * 4 + 0)));
                        uint _1595 = _1496 + 64u;
                        uint _1596 = _1595 + _1512;
                        _1603 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1596 < _1512) ? _1595 : _1596), 2147483584u) >> 2u) * 4 + 0));
                        uint _1604 = _1595 + 4u;
                        uint _1605 = _1604 + _1512;
                        _1612 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1605 < _1512) ? _1604 : _1605), 2147483584u) >> 2u) * 4 + 0));
                        uint _1613 = _1595 + 8u;
                        uint _1614 = _1613 + _1512;
                        _1621 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1614 < _1512) ? _1613 : _1614), 2147483584u) >> 2u) * 4 + 0));
                        uint _1622 = _1595 + 12u;
                        uint _1623 = _1622 + _1512;
                        _1630 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1623 < _1512) ? _1622 : _1623), 2147483584u) >> 2u) * 4 + 0));
                        _1631 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1522 < _1512) ? _1521 : _1522), 2147483584u) >> 2u) * 4 + 0)) - _482;
                        _1632 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1513 < _1512) ? _1496 : _1513), 2147483584u) >> 2u) * 4 + 0)) - _484;
                        _1633 = asfloat(heap_ByteAddressBuffer(_1503).Load<uint>((min(((_1531 < _1512) ? _1530 : _1531), 2147483584u) >> 2u) * 4 + 0)) - _486;
                        float _1634 = 0.0039215688593685626983642578125f * _1559;
                        float _1637 = (_1559 == 0.0f) ? 0.0f : _1634;
                        float _1638 = _1631 * _1631;
                        _1639 = _1631 == 0.0f;
                        _1642 = _1576 == 0.0f;
                        float _1644 = float(_1594 & 255u);
                        float _1647 = float((_1594 >> 8u) & 255u);
                        float _1651 = float((_1594 >> 16u) & 255u);
                        float _1653 = _1637 * _1647;
                        bool _1654 = _1637 == 0.0f;
                        _1657 = (_1654 || (_1647 == 0.0f)) ? 0.0f : _1653;
                        _1658 = mad(_1633, _1633, mad(_1632, _1632, _1639 ? 0.0f : _1638));
                        float _1659 = _1637 * _1644;
                        _1662 = (_1654 || (_1644 == 0.0f)) ? 0.0f : _1659;
                        float _1663 = _1637 * _1651;
                        _1666 = (_1654 || (_1651 == 0.0f)) ? 0.0f : _1663;
                        float _1667 = rsqrt(_1658);
                        float _1668 = _1667 * _1632;
                        bool _1669 = _1667 == 0.0f;
                        _1672 = (_1669 || (_1632 == 0.0f)) ? 0.0f : _1668;
                        float _1673 = _1667 * _1631;
                        _1675 = (_1669 || _1639) ? 0.0f : _1673;
                        float _1676 = _1667 * _1633;
                        _1679 = (_1669 || (_1633 == 0.0f)) ? 0.0f : _1676;
                        _1681 = (_1567 == 0.0f) && (_1642 && (_1585 == 0.0f));
                        uint _1750;
                        if (_1681)
                        {
                            _1750 = 1065353216u;
                        }
                        else
                        {
                            uint _1682 = _1496 + 44u;
                            uint _1683 = _1496 + 52u;
                            uint _1689 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                            uint _1690 = min(_1689, 999999u);
                            uint _1699 = asuint(asfloat(view_shifts.Load<uint>((min((min(_1689, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                            uint _1700 = _1682 + _1699;
                            float _1708 = _1576 * _1675;
                            uint _1712 = _1683 + _1699;
                            float _1719 = asfloat(heap_ByteAddressBuffer(_1690).Load<uint>((min(((_1712 < _1699) ? _1683 : _1712), 2147483584u) >> 2u) * 4 + 0));
                            float _1720 = (-0.0f) - _1672;
                            float _1721 = (-0.0f) - ((_1642 || (_1675 == 0.0f)) ? 0.0f : _1708);
                            float _1723 = (-0.0f) - _1585;
                            float _1726 = clamp(mad(_1723, _1679, mad(_1567, _1720, _1721)), 0.0f, 1.0f) - asfloat(heap_ByteAddressBuffer(_1690).Load<uint>((min(((_1700 < _1699) ? _1682 : _1700), 2147483584u) >> 2u) * 4 + 0));
                            float _1727 = _1726 * _1719;
                            float _1732 = clamp(((_1726 == 0.0f) || (_1719 == 0.0f)) ? 0.0f : _1727, 0.0f, 1.0f);
                            float _1733 = _1732 * _1732;
                            bool _1734 = _1732 == 0.0f;
                            float _1735 = _1734 ? 0.0f : _1733;
                            float _1736 = (-0.0f) - _1732;
                            float _1740 = _1735 * _1735;
                            float _1744 = mad((_1735 == 0.0f) ? 0.0f : _1740, mad(_1736, _1732, mad(_1736, _1732, 3.0f)), mad(_1732, _1736, _1732));
                            float _1745 = _1744 * _1732;
                            _1750 = asuint(((_1744 == 0.0f) || _1734) ? 0.0f : _1745);
                        }
                        float _1751 = _1547 * _1547;
                        bool _1755 = _1612 == 0.0f;
                        float _1757 = 1.0f / ((_1547 == 0.0f) ? 0.0f : _1751);
                        float _1758 = _1757 * _1658;
                        float _1762 = ((_1757 == 0.0f) || (_1658 == 0.0f)) ? 0.0f : _1758;
                        float _1763 = (-0.0f) - _1762;
                        float _1765 = clamp(mad(_1763, _1762, 1.0f), 0.0f, 1.0f);
                        uint _1766 = asuint(_1765);
                        uint _1783;
                        if ((_1603 == 0.0f) && (_1755 && (_1621 == 0.0f)))
                        {
                            _1783 = 1065353216u;
                        }
                        else
                        {
                            float _1769 = _1612 * _1631;
                            float _1772 = (-0.0f) - _1632;
                            float _1773 = (-0.0f) - ((_1755 || _1639) ? 0.0f : _1769);
                            float _1775 = (-0.0f) - _1621;
                            float _1777 = mad(_1775, _1633, mad(_1603, _1772, _1773)) + _1630;
                            float _1778 = clamp(_1777, 0.0f, 1.0f);
                            float _1779 = _1778 * _1778;
                            _1783 = asuint((_1778 == 0.0f) ? 0.0f : _1779);
                        }
                        float _1784 = _1765 * _1765;
                        float _1786 = (_1765 == 0.0f) ? 0.0f : _1784;
                        float _1787 = asfloat(_1750);
                        float _1788 = _1786 * _1787;
                        float _1792 = ((_1786 == 0.0f) || (_1787 == 0.0f)) ? 0.0f : _1788;
                        float _1793 = asfloat(_1783);
                        float _1794 = _1792 * _1793;
                        float _1798 = ((_1792 == 0.0f) || (_1793 == 0.0f)) ? 0.0f : _1794;
                        if ((0.0f < _1798) || (0.0f > _1798))
                        {
                            uint _1849;
                            if (_721)
                            {
                                float _1802 = _1360 * _1675;
                                float _1807 = mad(_1368, _1679, mad(_1364, _1672, (_1374 || (_1675 == 0.0f)) ? 0.0f : _1802));
                                float _1808 = abs(_1807);
                                float _1809 = 1.0f - _1808;
                                float _1812 = sqrt(_1809);
                                float _1814 = mad(_1808, mad(_1808, mad(_1808, -0.0187292993068695068359375f, 0.074261002242565155029296875f), -0.212114393711090087890625f), 1.570728778839111328125f);
                                float _1815 = _1812 * _1814;
                                float _1817 = (-0.0f) - _1812;
                                float _1823 = asfloat((!(0.0f <= _1807)) ? asuint(mad(_1817, _1814, 3.1415927410125732421875f)) : asuint(_1815)) - asfloat(_1471);
                                float _1828 = ((asuint(_1823) & 2147483647u) == 0u) ? 0.0f : max(0.0f, _1823);
                                float _1829 = 0.15915493667125701904296875f * _1828;
                                float _1834 = (-0.0f) - trunc((_1828 == 0.0f) ? 0.0f : _1829);
                                float _1835 = mad(_1828, 0.15915493667125701904296875f, _1834);
                                float _1837 = _1835 - round(_1835);
                                float _1839 = (_1835 == 0.0f) ? _1835 : _1837;
                                float _1840 = _1839 * 6.283185482025146484375f;
                                _1849 = asuint(clamp((abs(_1839) == 0.25f) ? 0.0f : cos(_1840), 0.0f, 1.0f));
                            }
                            else
                            {
                                _1849 = 1065353216u;
                            }
                            float _1850 = 9.9999994396249292094580596312881e-11f + _1658;
                            float _1852 = 1.0f / _1850;
                            float _1858 = max(min(1.0f, -0.999000012874603271484375f), min(max(1.0f, -0.999000012874603271484375f), 0.999000012874603271484375f));
                            uint _1859 = asuint(_1858);
                            float _1860 = _1858 * _1858;
                            float _1862 = (_1858 == 0.0f) ? 0.0f : _1860;
                            float _1863 = 9.9999994396249292094580596312881e-11f * _1852;
                            float _1865 = (_1852 == 0.0f) ? 0.0f : _1863;
                            uint _1869 = 1065351538u | asuint(_1865);
                            float _1874 = ((_1869 & 2147483647u) == 0u) ? asfloat(_1869) : min(0.99989998340606689453125f, _1865);
                            bool _1876 = _1862 > _1874;
                            float _1884 = asfloat(_1876 ? asuint(clamp(((_1859 & 2147483647u) == 0u) ? _1858 : max(_1858, _1858), 0.0f, 1.0f)) : _1859);
                            float _1885 = _1884 * _1874;
                            bool _1886 = _1884 == 0.0f;
                            uint _1891 = _1876 ? asuint((_1886 || (_1874 == 0.0f)) ? 0.0f : _1885) : asuint(_1874);
                            uint _1975;
                            uint _1976;
                            if (_1876)
                            {
                                _1975 = _1891;
                                _1976 = _1766;
                            }
                            else
                            {
                                float _1892 = asfloat(_1891);
                                float _1893 = 1.0f / _1892;
                                float _1894 = 1.0f - _1862;
                                float _1895 = rsqrt(_1894);
                                float _1896 = (-1.0f) + _1893;
                                float _1897 = sqrt(_1894);
                                float _1898 = rsqrt(_1896);
                                float _1899 = _1884 * _1895;
                                float _1902 = (_1886 || (_1895 == 0.0f)) ? 0.0f : _1899;
                                float _1903 = sqrt(_1896);
                                float _1904 = _1902 * _1903;
                                bool _1906 = _1903 == 0.0f;
                                float _1908 = ((_1902 == 0.0f) || _1906) ? 0.0f : _1904;
                                float _1909 = (-0.0f) - _1908;
                                float _1912 = sqrt(mad(_1909, _1908, 1.0f));
                                float _1913 = _1912 * _1897;
                                float _1917 = ((_1912 == 0.0f) || (_1897 == 0.0f)) ? 0.0f : _1913;
                                float _1918 = abs(_1908);
                                float _1920 = 1.0f - _1918;
                                float _1921 = _1917 * _1903;
                                bool _1922 = _1917 == 0.0f;
                                float _1926 = sqrt(_1920);
                                float _1927 = _1917 * _1898;
                                float _1930 = (_1922 || (_1898 == 0.0f)) ? 0.0f : _1927;
                                float _1932 = mad(_1918, mad(_1918, mad(_1918, -0.0187292993068695068359375f, 0.074261002242565155029296875f), -0.212114393711090087890625f), 1.570728778839111328125f);
                                float _1934 = _1926 * _1932;
                                float _1936 = (-0.0f) - _1926;
                                bool _1940 = !(1.0f >= _1930);
                                float _1942 = (-0.0f) - ((_1922 || _1906) ? 0.0f : _1921);
                                float _1944 = 1.0f / _1930;
                                float _1947 = asfloat(_1940 ? asuint(_1944) : asuint(_1930));
                                float _1948 = _1947 * _1947;
                                float _1956 = mad(mad(mad(mad(_1948, 0.02083509974181652069091796875f, -0.08513300120830535888671875f), _1948, 0.1801410019397735595703125f), _1948, -0.33029949665069580078125f), _1948, 0.999866008758544921875f);
                                float _1958 = _1947 * _1956;
                                float _1960 = (-0.0f) - _1947;
                                float _1966 = asfloat(_1940 ? asuint(mad(_1960, _1956, 1.57079637050628662109375f)) : asuint(_1958));
                                float _1967 = (-0.0f) - _1966;
                                float _1969 = mad(mad(asfloat((!((-0.0f) >= _1908)) ? asuint(mad(_1936, _1932, 3.1415927410125732421875f)) : asuint(_1934)), _1884, _1942), _1892, (!(0.0f <= _1930)) ? _1967 : _1966);
                                float _1970 = 0.3183098733425140380859375f * _1969;
                                _1975 = asuint((_1969 == 0.0f) ? 0.0f : _1970);
                                _1976 = asuint(_1932);
                            }
                            float _1977 = 0.7153999805450439453125f * _1657;
                            float _1985 = ((_1975 & 2147483647u) == 0u) ? 0.0f : max(0.0f, asfloat(_1975));
                            float _1986 = 10000001024.0f * _1798;
                            float _1989 = (_1798 == 0.0f) ? 0.0f : _1986;
                            float _1990 = asfloat(_1849);
                            float _1994 = _1989 * _1985;
                            float _1998 = ((_1989 == 0.0f) || (_1985 == 0.0f)) ? 0.0f : _1994;
                            float _1999 = mad(0.07209999859333038330078125f, _1666, mad(0.2125000059604644775390625f, _1662, (_1657 == 0.0f) ? 0.0f : _1977));
                            float _2001 = _1998 * _1999;
                            float _2005 = ((_1998 == 0.0f) || (_1999 == 0.0f)) ? 0.0f : _2001;
                            float _2007 = _2005 * _1990;
                            _2016 = asuint(((_2005 == 0.0f) || (_1990 == 0.0f)) ? 0.0f : _2007);
                            _2017 = uint((0.0f == _1990) && (0.0f < _2005)) & _1487;
                            _2018 = 1u;
                            _2019 = _1976;
                        }
                        else
                        {
                            _2016 = 0u;
                            _2017 = _1487;
                            _2018 = _1489;
                            _2019 = _1766;
                        }
                        bool _2020 = 0u != _2017;
                        bool _2021 = 0u != _2018;
                        _2022 = _2020 ? 4294967295u : 0u;
                        _2023 = _2021 ? 4294967295u : 0u;
                        float _2024 = asfloat(_2016);
                        bool _2025 = 9.9999999747524270787835121154785e-07f < _2024;
                        float _2027 = asfloat(_1481);
                        float _2029 = asfloat(_1478);
                        float _2041 = _2024 + asfloat(_1476);
                        _1477 = _2025 ? asuint(_2041) : _1476;
                        bool _2046 = _2025 && (_2024 > _2029);
                        _1482 = _2025 ? (_2046 ? _1478 : (_2025 ? asuint((((_2016 | _1481) & 2147483647u) == 0u) ? asfloat(_2016 & _1481) : max(_2024, _2027)) : _1481)) : _1481;
                        _1480 = _2025 ? asuint((((_2016 | _1478) & 2147483647u) == 0u) ? asfloat(_2016 & _1478) : max(_2024, _2029)) : _1478;
                        _1484 = _2025 ? (_2046 ? _1485 : (_2025 ? ((_2025 && (_2024 > _2027)) ? _1494 : _1483) : _1483)) : _1483;
                        _1486 = _2025 ? (_2046 ? _1494 : _1485) : _1485;
                        uint _1475 = _1474 + 1u;
                        uint _1473 = _1472 + 1u;
                        if ((_1475 == _849) || (_1473 >= 4096u))
                        {
                            break;
                        }
                        else
                        {
                            _1472 = _1473;
                            _1474 = _1475;
                            _1476 = _1477;
                            _1478 = _1480;
                            _1481 = _1482;
                            _1483 = _1484;
                            _1485 = _1486;
                            _1487 = uint(_2020);
                            _1489 = uint(_2021);
                            continue;
                        }
                    }
                    uint _2064 = uint(int(float(int(_1486))));
                    bool _2065 = int(4294967295u) < int(_2064);
                    uint _15484;
                    uint _15485;
                    uint _15486;
                    uint _15487;
                    bool _16422;
                    bool _17029;
                    if (_2065)
                    {
                        uint _2066 = _2064 * 92u;
                        uint _2071 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                        uint _2079 = asuint(asfloat(view_shifts.Load<uint>((min((min(_2071, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                        uint _2080 = _2066 + _2079;
                        uint _2083 = min(_2071, 999999u);
                        uint _2086 = min(((_2080 < _2079) ? _2066 : _2080), 2147483584u) >> 2u;
                        float3 _2097 = asfloat(uint3(heap_ByteAddressBuffer(_2083).Load<uint>(_2086 * 4 + 0), heap_ByteAddressBuffer(_2083).Load<uint>((_2086 + 1u) * 4 + 0), heap_ByteAddressBuffer(_2083).Load<uint>((_2086 + 2u) * 4 + 0)));
                        float _2098 = _2097.x;
                        float _2099 = _2097.y;
                        float _2100 = _2097.z;
                        uint _2101 = _2066 + 12u;
                        uint _2102 = _2101 + _2079;
                        float _2109 = asfloat(heap_ByteAddressBuffer(_2083).Load<uint>((min(((_2102 < _2079) ? _2101 : _2102), 2147483584u) >> 2u) * 4 + 0));
                        uint _2114 = asuint(asfloat(table_lists.Load<uint>((_95 >> 2u) * 4 + 0)));
                        uint _2115 = min(_2114, 999999u);
                        uint _2124 = asuint(asfloat(view_shifts.Load<uint>((min((min(_2114, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                        uint _2125 = 1520u + _2124;
                        uint _2138 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
                        bool _2140 = (_2138 >> 31u) != 0u;
                        uint _2144 = min((_2140 ? 606783u : _2138), 999999u);
                        uint _2149 = min(((_2140 ? (_2138 << 4u) : 0u) + 144u), 2147483584u) >> 2u;
                        float4 _2162 = asfloat(uint4(heap_ByteAddressBuffer(_2144).Load<uint>(_2149 * 4 + 0), heap_ByteAddressBuffer(_2144).Load<uint>((_2149 + 1u) * 4 + 0), heap_ByteAddressBuffer(_2144).Load<uint>((_2149 + 2u) * 4 + 0), heap_ByteAddressBuffer(_2144).Load<uint>((_2149 + 3u) * 4 + 0)));
                        float _2163 = _2162.x;
                        float _2164 = _2162.y;
                        float _2169 = _2162.w + _2162.z;
                        bool _2170 = 0.0f == float(((_714 >> 4u) & 1u) & 255u);
                        float _2172 = _2099 - _482;
                        float _2173 = _2098 - _484;
                        float _2174 = _2100 - _486;
                        float _2177 = _2172 * _2172;
                        bool _2178 = _2172 == 0.0f;
                        float _2185 = asfloat(2147483647u & asuint(_478));
                        float _2186 = 0.00999999977648258209228515625f * _2185;
                        float _2189 = (_2185 == 0.0f) ? 0.0f : _2186;
                        float _2192 = mad(_2174, _2174, mad(_2173, _2173, _2178 ? 0.0f : _2177));
                        float _2194 = rsqrt(_2192);
                        float _2197 = _2194 * _2172;
                        bool _2198 = _2194 == 0.0f;
                        float _2200 = (_2198 || _2178) ? 0.0f : _2197;
                        uint _2201 = asuint(_2200);
                        float _2202 = _2194 * _2173;
                        float _2205 = (_2198 || (_2173 == 0.0f)) ? 0.0f : _2202;
                        uint _2206 = asuint(_2205);
                        float _2207 = _2194 * _2174;
                        float _2210 = (_2198 || (_2174 == 0.0f)) ? 0.0f : _2207;
                        uint _2211 = asuint(_2210);
                        float _2212 = _1360 * _2200;
                        bool _2213 = _2200 == 0.0f;
                        float _2217 = (-0.0f) - asfloat((50.0f >= _2109) ? ((20.0f < _2109) ? 1077936128u : 1065353216u) : 1084227584u);
                        float _2218 = mad(_2217, _2169, sqrt(_2192));
                        float _2220 = mad(_1368, _2210, mad(_1364, _2205, (_1374 || _2213) ? 0.0f : _2212));
                        bool _2221 = 0.0f < _2220;
                        uint _2649;
                        uint _2650;
                        uint _2651;
                        uint _2652;
                        uint _2653;
                        uint _2654;
                        if (_2170 ? false : (!_2221))
                        {
                            _2649 = asuint(_2194);
                            _2650 = 1065353216u;
                            _2651 = _2019;
                            _2652 = _1494;
                            _2653 = asuint(_1250);
                            _2654 = 0u;
                        }
                        else
                        {
                            uint _2228 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
                            bool _2230 = (_2228 >> 31u) != 0u;
                            uint _2233 = _2230 ? (_2228 << 4u) : 0u;
                            uint _2234 = min((_2230 ? 606783u : _2228), 999999u);
                            uint _2238 = min((_2233 + 64u), 2147483584u) >> 2u;
                            float4 _2251 = asfloat(uint4(heap_ByteAddressBuffer(_2234).Load<uint>(_2238 * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2238 + 1u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2238 + 2u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2238 + 3u) * 4 + 0)));
                            float _2252 = _2251.x;
                            float _2253 = _2251.y;
                            float _2254 = _2251.z;
                            float _2255 = _2251.w;
                            uint _2258 = min((_2233 + 80u), 2147483584u) >> 2u;
                            float4 _2271 = asfloat(uint4(heap_ByteAddressBuffer(_2234).Load<uint>(_2258 * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2258 + 1u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2258 + 2u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2258 + 3u) * 4 + 0)));
                            float _2272 = _2271.x;
                            float _2273 = _2271.y;
                            float _2274 = _2271.z;
                            float _2275 = _2271.w;
                            uint _2278 = min((_2233 + 96u), 2147483584u) >> 2u;
                            float4 _2291 = asfloat(uint4(heap_ByteAddressBuffer(_2234).Load<uint>(_2278 * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2278 + 1u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2278 + 2u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2278 + 3u) * 4 + 0)));
                            float _2292 = _2291.x;
                            float _2293 = _2291.y;
                            float _2294 = _2291.z;
                            float _2295 = _2291.w;
                            uint _2299 = min((_2233 + 112u), 2147483584u) >> 2u;
                            float4 _2312 = asfloat(uint4(heap_ByteAddressBuffer(_2234).Load<uint>(_2299 * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2299 + 1u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2299 + 2u) * 4 + 0), heap_ByteAddressBuffer(_2234).Load<uint>((_2299 + 3u) * 4 + 0)));
                            float _2313 = _2312.x;
                            float _2315 = _2312.z;
                            float _2316 = _2312.w;
                            float _2317 = mad(_2189, _2164, _2163);
                            uint _2322 = asuint(asfloat(table_lists.Load<uint>((_120 >> 2u) * 4 + 0)));
                            uint _2323 = min(_2322, 999999u);
                            uint _2332 = asuint(asfloat(view_shifts.Load<uint>((min((min(_2322, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                            uint _2333 = 68u + _2332;
                            uint _2342 = 72u + _2332;
                            float _2351 = _2218 - _2317;
                            float _2353 = mad(_2317, _1364, _484);
                            float _2354 = mad(_2317, _1360, _482);
                            float _2355 = mad(_2317, _1368, _486);
                            float _2356 = min(_2351, 0.0f);
                            float _2365 = ((asuint(_2351) & 2147483647u) > 2139095040u) ? min(_2356, 2.25f) : max(_2356, min(max(_2351, 0.0f), 2.25f));
                            float _2366 = mad(_2365, _2205, _484);
                            float _2367 = mad(_2365, _2200, _482);
                            float _2368 = mad(_2365, _2210, _486);
                            float _2369 = _2255 * _2353;
                            bool _2370 = _2255 == 0.0f;
                            bool _2371 = _2353 == 0.0f;
                            float _2374 = _2252 * _2353;
                            bool _2375 = _2252 == 0.0f;
                            float _2378 = _2253 * _2353;
                            bool _2379 = _2253 == 0.0f;
                            float _2382 = _2255 * _2366;
                            bool _2383 = _2366 == 0.0f;
                            float _2386 = mad(asfloat(heap_ByteAddressBuffer(_2323).Load<uint>((min(((_2342 < _2332) ? 72u : _2342), 2147483584u) >> 2u) * 4 + 0)), _442, 5.588237762451171875f);
                            float _2389 = _2252 * _2366;
                            float _2392 = _2253 * _2366;
                            float _2400 = 0.005837149918079376220703125f * _2386;
                            float _2411 = _2316 + mad(_2295, _2355, mad(_2275, _2354, (_2370 || _2371) ? 0.0f : _2369));
                            float _2413 = _2313 + mad(_2292, _2355, mad(_2272, _2354, (_2375 || _2371) ? 0.0f : _2374));
                            float _2414 = (-0.0f) - _2312.y;
                            float _2415 = _2414 - mad(_2293, _2355, mad(_2273, _2354, (_2379 || _2371) ? 0.0f : _2378));
                            float _2416 = frac(mad(0.067110560834407806396484375f, mad(asfloat(heap_ByteAddressBuffer(_2323).Load<uint>((min(((_2333 < _2332) ? 68u : _2333), 2147483584u) >> 2u) * 4 + 0)), _446, 5.588237762451171875f), (_2386 == 0.0f) ? 0.0f : _2400));
                            float _2418 = (_2416 >= 1.0f) ? 0.999999940395355224609375f : _2416;
                            float _2421 = _2316 + mad(_2295, _2368, mad(_2275, _2367, (_2370 || _2383) ? 0.0f : _2382));
                            float _2422 = 1.0f / _2411;
                            float _2424 = _2415 + _2411;
                            float _2425 = _2424 * 0.5f;
                            float _2426 = _2413 + _2411;
                            float _2427 = _2426 * 0.5f;
                            float _2428 = _2313 + mad(_2292, _2368, mad(_2272, _2367, (_2375 || _2383) ? 0.0f : _2389));
                            float _2429 = _2414 - mad(_2293, _2368, mad(_2273, _2367, (_2379 || _2383) ? 0.0f : _2392));
                            float _2430 = 52.98291778564453125f * _2418;
                            float _2434 = 1.0f / _2421;
                            float _2435 = _2254 * _2353;
                            bool _2436 = _2254 == 0.0f;
                            float _2439 = _2428 + _2421;
                            float _2440 = _2439 * 0.5f;
                            float _2441 = _2429 + _2421;
                            float _2442 = _2441 * 0.5f;
                            float _2443 = frac((_2418 == 0.0f) ? 0.0f : _2430);
                            float _2445 = (_2443 >= 1.0f) ? 0.999999940395355224609375f : _2443;
                            float _2446 = _2427 * _2422;
                            bool _2448 = _2422 == 0.0f;
                            float _2450 = ((_2427 == 0.0f) || _2448) ? 0.0f : _2446;
                            float _2451 = _2425 * _2422;
                            float _2454 = ((_2425 == 0.0f) || _2448) ? 0.0f : _2451;
                            float _2455 = _2254 * _2366;
                            float _2459 = 0.16666667163372039794921875f * _2445;
                            float _2462 = (_2445 == 0.0f) ? 0.0f : _2459;
                            float _2464 = (-0.0f) - _2450;
                            float _2465 = mad(_2440, _2434, _2464);
                            float _2466 = (-0.0f) - _2454;
                            float _2467 = mad(_2442, _2434, _2466);
                            float _2468 = 1.0f + _2445;
                            float _2474 = 0.16666667163372039794921875f * _2468;
                            float _2476 = (_2468 == 0.0f) ? 0.0f : _2474;
                            float _2478 = _2315 + mad(_2294, _2355, mad(_2274, _2354, (_2436 || _2371) ? 0.0f : _2435));
                            float2 _2486 = asfloat(uint2(_743, heap_ByteAddressBuffer(_2234).Load<uint>(((min((_2233 + 160u), 2147483584u) >> 2u) + 1u) * 4 + 0)));
                            float _2487 = _2486.y;
                            uint _2493 = min(asuint(asfloat(table_lists.Load<uint>((_207 >> 2u) * 4 + 0))), 999999u);
                            float _2502 = 2.0f + _2445;
                            float _2505 = _2315 + mad(_2294, _2368, mad(_2274, _2367, (_2436 || _2383) ? 0.0f : _2455));
                            float _2506 = _2478 * _2422;
                            float _2509 = ((_2478 == 0.0f) || _2448) ? 0.0f : _2506;
                            float _2510 = 0.16666667163372039794921875f * _2502;
                            float _2512 = (_2502 == 0.0f) ? 0.0f : _2510;
                            float _2517 = 3.0f + _2445;
                            float _2518 = (-0.0f) - _2509;
                            float _2519 = mad(_2505, _2434, _2518);
                            float _2522 = 0.16666667163372039794921875f * _2517;
                            float _2524 = (_2517 == 0.0f) ? 0.0f : _2522;
                            float _2525 = (-0.0f) - _2519;
                            float _2526 = mad(_2478, _2422, _2525);
                            uint _2527 = asuint(_2526);
                            float _2531 = 4.0f + _2445;
                            float _2535 = 5.0f + _2445;
                            float _2537 = abs(_2519);
                            uint _2539 = asuint(_2537);
                            float _2545 = (((_2539 | _2527) & 2147483647u) == 0u) ? asfloat(_2539 & _2527) : max(_2537, _2526);
                            float _2546 = 0.16666667163372039794921875f * _2531;
                            float _2548 = (_2531 == 0.0f) ? 0.0f : _2546;
                            float _2552 = 0.16666667163372039794921875f * _2535;
                            float _2554 = (_2535 == 0.0f) ? 0.0f : _2552;
                            float _2555 = mad(_2487, _2545, _2509);
                            float _2558 = _2487 * _2545;
                            float _2562 = ((_2487 == 0.0f) || (_2545 == 0.0f)) ? 0.0f : _2558;
                            float _2575 = mad(_2462, _2519, _2555) - abs(heap_Texture2D_float4(_2493).SampleLevel(_53, float2(mad(_2462, _2465, _2450), mad(_2462, _2467, _2454)), 0.0f).x);
                            bool _2577 = abs(_2575) < _2562;
                            float _2579 = mad(_2476, _2519, _2555) - abs(heap_Texture2D_float4(_2493).SampleLevel(_53, float2(mad(_2476, _2465, _2450), mad(_2476, _2467, _2454)), 0.0f).x);
                            uint _2582 = (_2170 ? _2577 : (_2221 && _2577)) ? 0u : 1065353216u;
                            bool _2584 = abs(_2579) < _2562;
                            float _2585 = asfloat(_2582);
                            float _2586 = 0.100000001490116119384765625f * _2585;
                            float _2592 = mad(_2512, _2519, _2555) - abs(heap_Texture2D_float4(_2493).SampleLevel(_53, float2(mad(_2512, _2465, _2450), mad(_2512, _2467, _2454)), 0.0f).x);
                            uint _2596 = (_2170 ? _2584 : (_2221 && _2584)) ? asuint((_2585 == 0.0f) ? 0.0f : _2586) : _2582;
                            bool _2598 = abs(_2592) < _2562;
                            float _2599 = asfloat(_2596);
                            float _2600 = 0.20000000298023223876953125f * _2599;
                            float _2606 = mad(_2524, _2519, _2555) - abs(heap_Texture2D_float4(_2493).SampleLevel(_53, float2(mad(_2524, _2465, _2450), mad(_2524, _2467, _2454)), 0.0f).x);
                            float _2607 = mad(_2548, _2519, _2555);
                            uint _2612 = (_2170 ? _2598 : (_2221 && _2598)) ? asuint((_2599 == 0.0f) ? 0.0f : _2600) : _2596;
                            bool _2614 = abs(_2606) < _2562;
                            float _2616 = _2607 - abs(heap_Texture2D_float4(_2493).SampleLevel(_53, float2(mad(_2548, _2465, _2450), mad(_2548, _2467, _2454)), 0.0f).x);
                            float _2617 = asfloat(_2612);
                            float _2618 = 0.300000011920928955078125f * _2617;
                            float _2624 = mad(_2554, _2519, _2555) - abs(heap_Texture2D_float4(_2493).SampleLevel(_53, float2(mad(_2554, _2465, _2450), mad(_2554, _2467, _2454)), 0.0f).x);
                            uint _2627 = (_2170 ? _2614 : (_2221 && _2614)) ? asuint((_2617 == 0.0f) ? 0.0f : _2618) : _2612;
                            bool _2629 = abs(_2616) < _2562;
                            float _2630 = asfloat(_2627);
                            float _2631 = 0.4000000059604644775390625f * _2630;
                            uint _2638 = (_2170 ? _2629 : (_2221 && _2629)) ? asuint((_2630 == 0.0f) ? 0.0f : _2631) : _2627;
                            bool _2640 = abs(_2624) < _2562;
                            float _2641 = asfloat(_2638);
                            float _2642 = 0.5f * _2641;
                            _2649 = asuint(_2462);
                            _2650 = (_2170 ? _2640 : (_2221 && _2640)) ? asuint((_2641 == 0.0f) ? 0.0f : _2642) : _2638;
                            _2651 = asuint(_2607);
                            _2652 = asuint(_2468);
                            _2653 = asuint(_2422);
                            _2654 = asuint(_2512);
                        }
                        uint _2659 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
                        bool _2661 = (_2659 >> 31u) != 0u;
                        uint _2665 = min((_2661 ? 606783u : _2659), 999999u);
                        uint _2669 = min(((_2661 ? (_2659 << 4u) : 0u) + 128u), 2147483584u) >> 2u;
                        float4 _2677 = asfloat(uint4(_743, _743, heap_ByteAddressBuffer(_2665).Load<uint>((_2669 + 2u) * 4 + 0), heap_ByteAddressBuffer(_2665).Load<uint>((_2669 + 3u) * 4 + 0)));
                        float _2680 = abs(_2220);
                        uint _2682 = asuint(_2680);
                        float _2690 = (-140.0f) + _2185;
                        uint _2692 = (0u != (3u & (asuint(asfloat(heap_ByteAddressBuffer(_2115).Load<uint>((min(((_2125 < _2124) ? 1520u : _2125), 2147483584u) >> 2u) * 4 + 0))) ^ (_139 ^ _137)))) ? 32u : 160u;
                        float _2693 = 1.0f / ((((1036831949u | _2682) & 2147483647u) == 0u) ? asfloat(1036831949u & _2682) : max(0.100000001490116119384765625f, _2680));
                        float _2694 = 0.01666666753590106964111328125f * _2690;
                        float _2698 = clamp((_2690 == 0.0f) ? 0.0f : _2694, 0.0f, 1.0f);
                        uint _2699 = 516u | _2692;
                        float _2701 = (-2.0f) * _2698;
                        float _2702 = _2701 + 3.0f;
                        float _2703 = _2698 * _2698;
                        float _2705 = (_2698 == 0.0f) ? 0.0f : _2703;
                        float _2706 = (-5.0f) * _2705;
                        float _2712 = mad(_2677.w, _2189, _2677.z);
                        float _2722 = mad((_2705 == 0.0f) ? 0.0f : _2706, _2702, 8.5f);
                        float _2730 = _2218 - _2712;
                        uint _2731 = asuint(_2730);
                        float _2771 = mad(0.20000000298023223876953125f, _2693, _2712) + _2722;
                        float _2772 = _2771 + _2712;
                        float _2773 = _2730 - _2771;
                        uint _2774 = asuint(_2773);
                        // site 1 (console E 0x1ab0, X 0x2660): structure view 0, flags v15 (_2699, per lane: 0x224 or 0x2a4), mask 0xc0,
                        // t min v79 (_2712), t max v40 (_2730); origin v70, v71, v72 (_485, _483, _487); direction v73, v74, v75
                        // (_2205, _2200, _2210).
                        float3 site1_origin = float3(_485, _483, _487);
                        float3 site1_direction = float3(_2205, _2200, _2210);
                        // Clamp the ray start to +0 but keep NaN for the ordered interval test.
                        float site1_tmin = (_2712 > 0.0f || isnan(_2712)) ? _2712 : 0.0f;
                        float site1_tmax = _2730;
                        bool site1_hit = false;
                        uint site1_contribution = 0u;
                        uint site1_geometry = 0u;
                        uint site1_count = 0u;
                        if ((site1_tmin <= site1_tmax) && !any(isnan(site1_origin)) && !any(isnan(site1_direction)))
                        {
                            RayDesc site1_ray = {site1_origin, site1_tmin, site1_direction, site1_tmax};
                            RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> site1_q;
                            site1_q.TraceRayInline(scene0, _2699, 192u, site1_ray);
                            while (site1_q.Proceed())
                            {
                                // The title's stop (console 0x1ac0 and 0x21cc count, 0x2594 compares): the walk goes on
                                // while the count is below 0xffff.
                                site1_count = site1_count + 1u;
                                if (!(site1_count < 65535u))
                                {
                                    site1_q.Abort();
                                    break;
                                }
                                // No candidate body: the walk commits a non-opaque triangle the culls keep as it commits an opaque one.
                                if (site1_q.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE)
                                {
                                    site1_q.CommitNonOpaqueTriangleHit();
                                }
                            }
                            site1_hit = site1_q.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
                            if (site1_hit)
                            {
                                site1_contribution = site1_q.CommittedInstanceContributionToHitGroupIndex();
                                site1_geometry = site1_q.CommittedGeometryIndex();
                            }
                        }
                        // At X: v35 (triangle) and v36 (instance) 1 on a hit, else 0; v39 (the count) the loop's count,
                        // which the code after takes past 0xfffe as shadowed (0x2664). The other registers the walk
                        // writes are given their values at E: the code after X reads them only as the walk of site 2
                        // does.
                        uint _5522 = _2649;
                        uint _5523 = site1_hit ? 1u : 0u;
                        uint _5524 = site1_hit ? 1u : 0u;
                        uint _5525 = site1_count;
                        uint _5526 = 0u;
                        uint _5527 = _2654;
                        uint _5528 = 0u;
                        uint _5529 = _1292;
                        bool _17013 = _17010;
                        bool _16424 = true;
                        uint _16574;
                        uint _16577;
                        uint _16580;
                        uint _16583;
                        bool _17028;
                        bool _17034;
                        if (_16424)
                        {
                            bool _5531 = 65534u < _5525;
                            bool _5535 = 0u != _5523;
                            bool _5537 = 0u != (_5535 ? ((4u > (4u & _5523)) ? 1u : 2u) : 0u);
                            uint _5700;
                            uint _5701;
                            uint _5702;
                            uint _5703;
                            if (_5531 ? false : (!_5537))
                            {
                                _5700 = 4294967295u;
                                _5701 = 0u;
                                _5702 = _2651;
                                _5703 = _5525;
                            }
                            else
                            {
                                // 0x26e0 instance +52: the committed hit's contribution; 0x2708 instance +60 (base 0) and 0x2738 triangle +48,
                                // >> 8: its geometry index.
                                uint64_t _5545 = uint64_t(_5524 >> 3u) << 6ull;
                                uint _5549 = uint(_5545) + (_195 & 4294967040u);
                                bool _5556 = 0u != _5524;
                                uint _5557 = 52u | _5549;
                                uint _5592 = site1_contribution;
                                bool _5598 = _5556 ? (!_5535) : true;
                                uint _5696;
                                uint _5697;
                                uint _5698;
                                if (_5531 ? _5598 : (_5537 ? _5598 : true))
                                {
                                    _5696 = 0u;
                                    _5697 = _5549;
                                    _5698 = _5557;
                                }
                                else
                                {
                                    _5696 = site1_geometry;
                                    _5697 = uint((uint64_t(_5523 >> 3u) << 6ull) >> 32ull);
                                    _5698 = 0u;
                                }
                                _5700 = _5696 + (16383u & asuint(asfloat(_5592)));
                                _5701 = 4294967295u;
                                _5702 = _5697;
                                _5703 = _5698;
                            }
                            uint _8646;
                            uint _8647;
                            uint _8648;
                            uint _8649;
                            uint _8650;
                            uint _8651;
                            uint _8652;
                            bool _16440;
                            bool _17017;
                            if (4294967295u == _5701)
                            {
                                _8646 = _5522;
                                _8647 = _5700;
                                _8648 = _5701;
                                _8649 = _5702;
                                _8650 = _5703;
                                _8651 = _5527;
                                _8652 = _5528;
                                _17017 = _17013;
                                _16440 = true;
                            }
                            else
                            {
                                // site 2 (console E 0x2808, X 0x33b0): structure view 1, flags v15 (_2699, per lane: 0x224 or 0x2a4), mask 0xc0,
                                // t min v32 (_2772), t max v33 (_2773); origin v70, v71, v72 (_485, _483, _487); direction v73, v74, v75
                                // (_2205, _2200, _2210).
                                float3 site2_origin = float3(_485, _483, _487);
                                float3 site2_direction = float3(_2205, _2200, _2210);
                                float site2_tmin = (_2772 > 0.0f || isnan(_2772)) ? _2772 : 0.0f;
                                float site2_tmax = _2773;
                                bool site2_hit = false;
                                uint site2_contribution = 0u;
                                uint site2_geometry = 0u;
                                uint site2_count = 0u;
                                if ((site2_tmin <= site2_tmax) && !any(isnan(site2_origin)) && !any(isnan(site2_direction)))
                                {
                                    RayDesc site2_ray = {site2_origin, site2_tmin, site2_direction, site2_tmax};
                                    RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> site2_q;
                                    site2_q.TraceRayInline(scene1, _2699, 192u, site2_ray);
                                    while (site2_q.Proceed())
                                    {
                                        // The title's stop (console 0x2818 and 0x2f24 count, 0x32e4 compares): the walk
                                        // goes on while the count is below 0xffff.
                                        site2_count = site2_count + 1u;
                                        if (!(site2_count < 65535u))
                                        {
                                            site2_q.Abort();
                                            break;
                                        }
                                        // No candidate body: the walk commits a non-opaque triangle the culls keep as it commits an opaque one.
                                        if (site2_q.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE)
                                        {
                                            site2_q.CommitNonOpaqueTriangleHit();
                                        }
                                    }
                                    site2_hit = site2_q.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
                                    if (site2_hit)
                                    {
                                        site2_contribution = site2_q.CommittedInstanceContributionToHitGroupIndex();
                                        site2_geometry = site2_q.CommittedGeometryIndex();
                                    }
                                }
                                // v77, v78 (the inverse direction's z and y, set before E) as they are at X.
                                float _5758 = 1.0f / _2210;
                                uint _5759 = asuint(_5758);
                                float _5760 = 1.0f / _2200;
                                uint _5761 = asuint(_5760);
                                // At X: v35 (triangle) and v36 (instance) 1 on a hit, else 0; v37 (the count) the
                                // loop's count, which the code after takes past 0xfffe as shadowed (0x33b4). The other
                                // registers the walk writes are given their values at E: the code after X reads them
                                // only as the walks of sites 3 and 4 do.
                                uint _8473 = _5522;
                                uint _8474 = site2_hit ? 1u : 0u;
                                uint _8475 = site2_hit ? 1u : 0u;
                                uint _8476 = site2_count;
                                uint _8477 = _5759;
                                uint _8478 = _5761;
                                uint _8479 = _5527;
                                uint _8480 = _5528;
                                bool _17016 = _17013;
                                bool _16442 = true;
                                uint _16767;
                                uint _16769;
                                uint _16771;
                                uint _16773;
                                uint _16775;
                                uint _16777;
                                uint _16779;
                                bool _17039;
                                if (_16442)
                                {
                                    bool _8482 = 65534u < _8476;
                                    bool _8485 = 0u != _8474;
                                    bool _8487 = 0u != (_8485 ? ((4u > (4u & _8474)) ? 1u : 2u) : 0u);
                                    uint _16766;
                                    uint _16768;
                                    uint _16770;
                                    uint _16772;
                                    uint _16774;
                                    uint _16776;
                                    uint _16778;
                                    if (_8482 ? false : (!_8487))
                                    {
                                        _16766 = _8473;
                                        _16768 = _5700;
                                        _16770 = _8476;
                                        _16772 = _8477;
                                        _16774 = _8478;
                                        _16776 = _8479;
                                        _16778 = _8480;
                                    }
                                    else
                                    {
                                        // 0x3428 instance +52: the committed hit's contribution; 0x344c instance +60 (base 0) and 0x3480 triangle +48,
                                        // >> 8: its geometry index.
                                        bool _8505 = 0u != _8475;
                                        uint _8541 = site2_contribution;
                                        bool _8546 = _8505 ? (!_8485) : true;
                                        uint _8644;
                                        if (_8482 ? _8546 : (_8487 ? _8546 : true))
                                        {
                                            _8644 = 0u;
                                        }
                                        else
                                        {
                                            _8644 = site2_geometry;
                                        }
                                        _16766 = _8473;
                                        _16768 = _8644 + (16383u & asuint(asfloat(_8541)));
                                        _16770 = _8476;
                                        _16772 = _8477;
                                        _16774 = _8478;
                                        _16776 = _8479;
                                        _16778 = _8480;
                                    }
                                    _16767 = _16766;
                                    _16769 = _16768;
                                    _16771 = _16770;
                                    _16773 = _16772;
                                    _16775 = _16774;
                                    _16777 = _16776;
                                    _16779 = _16778;
                                    _17039 = true;
                                }
                                else
                                {
                                    _16767 = _743;
                                    _16769 = _743;
                                    _16771 = _743;
                                    _16773 = _743;
                                    _16775 = _743;
                                    _16777 = _743;
                                    _16779 = _743;
                                    _17039 = false;
                                }
                                _8646 = _16767;
                                _8647 = _16769;
                                _8648 = _16771;
                                _8649 = _16773;
                                _8650 = _16775;
                                _8651 = _16777;
                                _8652 = _16779;
                                _17017 = _17016;
                                _16440 = _17039;
                            }
                            uint _16573;
                            uint _16576;
                            uint _16579;
                            uint _16582;
                            bool _17027;
                            bool _17033;
                            if (_16440)
                            {
                                uint _8656 = min((((_87 + 256u) >> 5u) << 2u), 2147483584u);
                                uint _8690;
                                if (int(4294967295u) < int(_8647))
                                {
                                    uint _8660 = (_8647 * 116u) + 4u;
                                    uint _8665 = asuint(asfloat(table_lists.Load<uint>((_8656 >> 2u) * 4 + 0)));
                                    uint _8673 = asuint(asfloat(view_shifts.Load<uint>((min((min(_8665, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                    uint _8674 = _8660 + _8673;
                                    uint _8677 = min(_8665, 999999u);
                                    _8690 = (1u == (1u & (asuint(asfloat(heap_ByteAddressBuffer(_8677).Load<uint>((min(((_8674 < _8673) ? _8660 : _8674), 2147483584u) >> 2u) * 4 + 0))) >> 4u))) ? 1056964608u : 0u;
                                }
                                else
                                {
                                    _8690 = 1065353216u;
                                }
                                float _8691 = asfloat(_8690);
                                float _8692 = asfloat(_2650);
                                float _8693 = _8691 * _8692;
                                uint _8702 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                                uint _8710 = asuint(asfloat(view_shifts.Load<uint>((min((min(_8702, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                uint _8711 = _2101 + _8710;
                                uint _8714 = min(_8702, 999999u);
                                uint _8722 = _2066 + 16u;
                                uint _8723 = _8722 + _8710;
                                uint _8727 = min(((_8723 < _8710) ? _8722 : _8723), 2147483584u) >> 2u;
                                float3 _8737 = asfloat(uint3(heap_ByteAddressBuffer(_8714).Load<uint>(_8727 * 4 + 0), heap_ByteAddressBuffer(_8714).Load<uint>((_8727 + 1u) * 4 + 0), heap_ByteAddressBuffer(_8714).Load<uint>((_8727 + 2u) * 4 + 0)));
                                float _8741 = _2099 * _2099;
                                float _8746 = sqrt(mad(_2100, _2100, mad(_2098, _2098, (_2099 == 0.0f) ? 0.0f : _8741)));
                                uint _8747 = 2147483647u & asuint(asfloat(heap_ByteAddressBuffer(_8714).Load<uint>((min(((_8711 < _8710) ? _2101 : _8711), 2147483584u) >> 2u) * 4 + 0)));
                                bool _8748 = 0.0f == _8737.x;
                                bool _8749 = 0.0f == _8737.y;
                                bool _8750 = 0.0f == _8737.z;
                                uint _8846;
                                if (_8748 && (_8749 && _8750))
                                {
                                    _8846 = _8747;
                                }
                                else
                                {
                                    uint _8753 = _2066 + 44u;
                                    uint _8758 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                                    uint _8766 = asuint(asfloat(view_shifts.Load<uint>((min((min(_8758, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                    uint _8767 = _8753 + _8766;
                                    uint _8770 = min(_8758, 999999u);
                                    float _8776 = asfloat(heap_ByteAddressBuffer(_8770).Load<uint>((min(((_8767 < _8766) ? _8753 : _8767), 2147483584u) >> 2u) * 4 + 0));
                                    float _8777 = abs(_8776);
                                    float _8778 = 1.0f - _8777;
                                    bool _8780 = !(0.0f <= _8776);
                                    float _8781 = sqrt(_8778);
                                    float _8783 = mad(_8777, mad(_8777, mad(_8777, -0.0187292993068695068359375f, 0.074261002242565155029296875f), -0.212114393711090087890625f), 1.570728778839111328125f);
                                    float _8784 = _8781 * _8783;
                                    float _8786 = (-0.0f) - _8781;
                                    float _8793 = asfloat((_8748 ? (_8749 ? (_8750 ? false : _8780) : _8780) : _8780) ? asuint(mad(_8786, _8783, 3.1415927410125732421875f)) : asuint(_8784));
                                    float _8794 = 0.15915493667125701904296875f * _8793;
                                    float _8798 = (-0.0f) - trunc((_8793 == 0.0f) ? 0.0f : _8794);
                                    float _8799 = mad(_8793, 0.15915493667125701904296875f, _8798);
                                    bool _8801 = 0.785398185253143310546875f < _8793;
                                    float _8807 = _8799 - round(_8799);
                                    float _8809 = (_8799 == 0.0f) ? _8799 : _8807;
                                    float _8810 = _8809 * 6.283185482025146484375f;
                                    uint _8816 = (_8748 ? (_8749 ? (_8750 ? false : _8801) : _8801) : _8801) ? asuint((abs(_8809) == 0.5f) ? 0.0f : sin(_8810)) : asuint(_8799);
                                    bool _8817 = !_8801;
                                    bool _8820 = _8748 ? (_8749 ? (_8750 ? false : _8817) : _8817) : _8817;
                                    float _8821 = asfloat(_8816);
                                    float _8823 = _8821 - round(_8821);
                                    float _8825 = (_8821 == 0.0f) ? _8821 : _8823;
                                    float _8826 = _8825 * 6.283185482025146484375f;
                                    float _8834 = 1.0f / asfloat(_8820 ? asuint((abs(_8825) == 0.25f) ? 0.0f : cos(_8826)) : _8816);
                                    float _8835 = _8834 * 0.5f;
                                    float _8838 = asfloat(_8820 ? asuint(_8835) : _8816);
                                    float _8839 = asfloat(_8747);
                                    float _8840 = _8838 * _8839;
                                    _8846 = asuint(((_8838 == 0.0f) || (_8839 == 0.0f)) ? 0.0f : _8840);
                                }
                                uint _8851 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
                                bool _8853 = (_8851 >> 31u) != 0u;
                                uint _8857 = min((_8853 ? 606783u : _8851), 999999u);
                                uint _8861 = min(((_8853 ? (_8851 << 4u) : 0u) + 160u), 2147483584u) >> 2u;
                                float3 _8869 = asfloat(uint3(_743, heap_ByteAddressBuffer(_8857).Load<uint>((_8861 + 1u) * 4 + 0), heap_ByteAddressBuffer(_8857).Load<uint>((_8861 + 2u) * 4 + 0)));
                                float _8870 = _8869.y;
                                float _8872 = 0.60000002384185791015625f * _8746;
                                float _8876 = (-1.0f) + (((_8691 == 0.0f) || (_8692 == 0.0f)) ? 0.0f : _8693);
                                float _8878 = 1.0f / ((_8746 == 0.0f) ? 0.0f : _8872);
                                float _8880 = (-0.0f) - _8869.z;
                                float _8881 = mad(asfloat(_8846), _8878, _8880);
                                float _8882 = 40.0f * _8881;
                                float _8886 = clamp((_8881 == 0.0f) ? 0.0f : _8882, 0.0f, 1.0f);
                                float _8887 = _8886 * _8886;
                                float _8889 = (_8886 == 0.0f) ? 0.0f : _8887;
                                float _8890 = (-2.0f) * _8886;
                                float _8891 = _8890 + 3.0f;
                                float _8892 = _8889 * _8876;
                                float _8897 = mad(((_8889 == 0.0f) || (_8876 == 0.0f)) ? 0.0f : _8892, _8891, 1.0f);
                                uint _8899 = uint(int(float(int(_1484))));
                                float _8900 = asfloat(_1480);
                                float _8901 = _8897 * _8900;
                                uint _15477;
                                uint _15478;
                                uint _15479;
                                uint _15480;
                                bool _16452;
                                bool _17026;
                                if (int(4294967295u) < int(_8899))
                                {
                                    uint _8907 = _8899 * 92u;
                                    uint _8912 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                                    uint _8920 = asuint(asfloat(view_shifts.Load<uint>((min((min(_8912, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                    uint _8921 = _8907 + _8920;
                                    uint _8924 = min(_8912, 999999u);
                                    uint _8927 = min(((_8921 < _8920) ? _8907 : _8921), 2147483584u) >> 2u;
                                    float3 _8937 = asfloat(uint3(heap_ByteAddressBuffer(_8924).Load<uint>(_8927 * 4 + 0), heap_ByteAddressBuffer(_8924).Load<uint>((_8927 + 1u) * 4 + 0), heap_ByteAddressBuffer(_8924).Load<uint>((_8927 + 2u) * 4 + 0)));
                                    float _8938 = _8937.x;
                                    float _8939 = _8937.y;
                                    float _8940 = _8937.z;
                                    uint _8941 = _8907 + 12u;
                                    uint _8942 = _8941 + _8920;
                                    float _8949 = asfloat(heap_ByteAddressBuffer(_8924).Load<uint>((min(((_8942 < _8920) ? _8941 : _8942), 2147483584u) >> 2u) * 4 + 0));
                                    float _8950 = asfloat(_1482);
                                    float _8951 = _8900 + _8950;
                                    float _8953 = _8939 - _482;
                                    float _8954 = _8938 - _484;
                                    float _8955 = _8940 - _486;
                                    float _8957 = _8953 * _8953;
                                    bool _8958 = _8953 == 0.0f;
                                    float _8964 = mad(_8955, _8955, mad(_8954, _8954, _8958 ? 0.0f : _8957));
                                    float _8965 = rsqrt(_8964);
                                    float _8966 = _8965 * _8953;
                                    bool _8967 = _8965 == 0.0f;
                                    float _8969 = (_8967 || _8958) ? 0.0f : _8966;
                                    uint _8970 = asuint(_8969);
                                    float _8971 = _8965 * _8954;
                                    float _8974 = (_8967 || (_8954 == 0.0f)) ? 0.0f : _8971;
                                    uint _8975 = asuint(_8974);
                                    float _8976 = _8965 * _8955;
                                    float _8979 = (_8967 || (_8955 == 0.0f)) ? 0.0f : _8976;
                                    uint _8980 = asuint(_8979);
                                    float _8982 = _1360 * _8969;
                                    bool _8983 = _8969 == 0.0f;
                                    float _8988 = (-0.0f) - asfloat((50.0f >= _8949) ? ((20.0f < _8949) ? 1077936128u : 1065353216u) : 1084227584u);
                                    float _8989 = mad(_8988, _2169, sqrt(_8964));
                                    float _8990 = mad(_1368, _8979, mad(_1364, _8974, (_1374 || _8983) ? 0.0f : _8982));
                                    bool _8991 = 0.0f < _8990;
                                    uint _9390;
                                    uint _9391;
                                    uint _9392;
                                    uint _9393;
                                    if (_2170 ? false : (!_8991))
                                    {
                                        _9390 = 1065353216u;
                                        _9391 = _8648;
                                        _9392 = _8649;
                                        _9393 = _8650;
                                    }
                                    else
                                    {
                                        uint _8998 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
                                        bool _9000 = (_8998 >> 31u) != 0u;
                                        uint _9003 = _9000 ? (_8998 << 4u) : 0u;
                                        uint _9004 = min((_9000 ? 606783u : _8998), 999999u);
                                        uint _9008 = min((_9003 + 64u), 2147483584u) >> 2u;
                                        float4 _9021 = asfloat(uint4(heap_ByteAddressBuffer(_9004).Load<uint>(_9008 * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9008 + 1u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9008 + 2u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9008 + 3u) * 4 + 0)));
                                        float _9022 = _9021.x;
                                        float _9023 = _9021.y;
                                        float _9024 = _9021.z;
                                        float _9025 = _9021.w;
                                        uint _9028 = min((_9003 + 80u), 2147483584u) >> 2u;
                                        float4 _9041 = asfloat(uint4(heap_ByteAddressBuffer(_9004).Load<uint>(_9028 * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9028 + 1u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9028 + 2u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9028 + 3u) * 4 + 0)));
                                        float _9042 = _9041.x;
                                        float _9043 = _9041.y;
                                        float _9044 = _9041.z;
                                        float _9045 = _9041.w;
                                        uint _9048 = min((_9003 + 96u), 2147483584u) >> 2u;
                                        float4 _9061 = asfloat(uint4(heap_ByteAddressBuffer(_9004).Load<uint>(_9048 * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9048 + 1u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9048 + 2u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9048 + 3u) * 4 + 0)));
                                        float _9062 = _9061.x;
                                        float _9063 = _9061.y;
                                        float _9064 = _9061.z;
                                        float _9065 = _9061.w;
                                        uint _9068 = min((_9003 + 112u), 2147483584u) >> 2u;
                                        float4 _9081 = asfloat(uint4(heap_ByteAddressBuffer(_9004).Load<uint>(_9068 * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9068 + 1u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9068 + 2u) * 4 + 0), heap_ByteAddressBuffer(_9004).Load<uint>((_9068 + 3u) * 4 + 0)));
                                        float _9082 = _9081.x;
                                        float _9084 = _9081.z;
                                        float _9085 = _9081.w;
                                        float _9086 = mad(_2189, _2164, _2163);
                                        uint _9091 = asuint(asfloat(table_lists.Load<uint>((_120 >> 2u) * 4 + 0)));
                                        uint _9092 = min(_9091, 999999u);
                                        uint _9101 = asuint(asfloat(view_shifts.Load<uint>((min((min(_9091, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                        uint _9102 = 68u + _9101;
                                        uint _9110 = 72u + _9101;
                                        float _9118 = _8989 - _9086;
                                        float _9120 = mad(_9086, _1364, _484);
                                        float _9121 = mad(_9086, _1360, _482);
                                        float _9122 = mad(_9086, _1368, _486);
                                        float _9123 = min(_9118, 0.0f);
                                        float _9130 = ((asuint(_9118) & 2147483647u) > 2139095040u) ? min(_9123, 2.25f) : max(_9123, min(max(_9118, 0.0f), 2.25f));
                                        float _9131 = mad(_9130, _8974, _484);
                                        float _9132 = mad(_9130, _8969, _482);
                                        float _9133 = mad(_9130, _8979, _486);
                                        float _9134 = _9025 * _9120;
                                        bool _9135 = _9025 == 0.0f;
                                        bool _9136 = _9120 == 0.0f;
                                        float _9139 = _9022 * _9120;
                                        bool _9140 = _9022 == 0.0f;
                                        float _9143 = _9023 * _9120;
                                        bool _9144 = _9023 == 0.0f;
                                        float _9147 = _9025 * _9131;
                                        bool _9148 = _9131 == 0.0f;
                                        float _9151 = mad(asfloat(heap_ByteAddressBuffer(_9092).Load<uint>((min(((_9110 < _9101) ? 72u : _9110), 2147483584u) >> 2u) * 4 + 0)), _442, 5.588237762451171875f);
                                        float _9153 = _9022 * _9131;
                                        float _9156 = _9023 * _9131;
                                        float _9163 = 0.005837149918079376220703125f * _9151;
                                        float _9173 = _9085 + mad(_9065, _9122, mad(_9045, _9121, (_9135 || _9136) ? 0.0f : _9134));
                                        float _9176 = _9082 + mad(_9062, _9122, mad(_9042, _9121, (_9140 || _9136) ? 0.0f : _9139));
                                        float _9177 = _9085 + mad(_9065, _9133, mad(_9045, _9132, (_9135 || _9148) ? 0.0f : _9147));
                                        float _9178 = frac(mad(0.067110560834407806396484375f, mad(asfloat(heap_ByteAddressBuffer(_9092).Load<uint>((min(((_9102 < _9101) ? 68u : _9102), 2147483584u) >> 2u) * 4 + 0)), _446, 5.588237762451171875f), (_9151 == 0.0f) ? 0.0f : _9163));
                                        float _9180 = (_9178 >= 1.0f) ? 0.999999940395355224609375f : _9178;
                                        float _9181 = (-0.0f) - _9081.y;
                                        float _9182 = _9181 - mad(_9063, _9122, mad(_9043, _9121, (_9144 || _9136) ? 0.0f : _9143));
                                        float _9183 = 1.0f / _9173;
                                        float _9184 = _9176 + _9173;
                                        float _9185 = _9184 * 0.5f;
                                        float _9186 = _9181 - mad(_9063, _9133, mad(_9043, _9132, (_9144 || _9148) ? 0.0f : _9156));
                                        float _9187 = 52.98291778564453125f * _9180;
                                        float _9190 = _9182 + _9173;
                                        float _9191 = _9190 * 0.5f;
                                        float _9192 = _9082 + mad(_9062, _9133, mad(_9042, _9132, (_9140 || _9148) ? 0.0f : _9153));
                                        float _9193 = 1.0f / _9177;
                                        float _9194 = _9186 + _9177;
                                        float _9195 = _9194 * 0.5f;
                                        float _9196 = frac((_9180 == 0.0f) ? 0.0f : _9187);
                                        float _9198 = (_9196 >= 1.0f) ? 0.999999940395355224609375f : _9196;
                                        float _9199 = _9024 * _9120;
                                        bool _9200 = _9024 == 0.0f;
                                        float _9203 = _9192 + _9177;
                                        float _9204 = _9203 * 0.5f;
                                        float _9205 = _9185 * _9183;
                                        bool _9207 = _9183 == 0.0f;
                                        float _9209 = ((_9185 == 0.0f) || _9207) ? 0.0f : _9205;
                                        float _9210 = _9191 * _9183;
                                        float _9213 = ((_9191 == 0.0f) || _9207) ? 0.0f : _9210;
                                        float _9214 = 0.16666667163372039794921875f * _9198;
                                        float _9216 = (_9198 == 0.0f) ? 0.0f : _9214;
                                        float _9217 = 1.0f + _9198;
                                        float _9218 = _9024 * _9131;
                                        float _9221 = (-0.0f) - _9209;
                                        float _9222 = mad(_9204, _9193, _9221);
                                        float _9224 = (-0.0f) - _9213;
                                        float _9225 = mad(_9195, _9193, _9224);
                                        float _9228 = 0.16666667163372039794921875f * _9217;
                                        float _9230 = (_9217 == 0.0f) ? 0.0f : _9228;
                                        uint _9243 = min(asuint(asfloat(table_lists.Load<uint>((_207 >> 2u) * 4 + 0))), 999999u);
                                        float _9251 = 2.0f + _9198;
                                        float _9252 = _9084 + mad(_9064, _9122, mad(_9044, _9121, (_9200 || _9136) ? 0.0f : _9199));
                                        float _9256 = 3.0f + _9198;
                                        float _9257 = _9084 + mad(_9064, _9133, mad(_9044, _9132, (_9200 || _9148) ? 0.0f : _9218));
                                        float _9258 = 0.16666667163372039794921875f * _9251;
                                        float _9260 = (_9251 == 0.0f) ? 0.0f : _9258;
                                        float _9261 = _9252 * _9183;
                                        float _9264 = ((_9252 == 0.0f) || _9207) ? 0.0f : _9261;
                                        float _9265 = 0.16666667163372039794921875f * _9256;
                                        float _9267 = (_9256 == 0.0f) ? 0.0f : _9265;
                                        float _9270 = (-0.0f) - _9264;
                                        float _9271 = mad(_9257, _9193, _9270);
                                        float _9277 = 4.0f + _9198;
                                        float _9278 = 5.0f + _9198;
                                        float _9282 = 0.16666667163372039794921875f * _9277;
                                        float _9284 = (_9277 == 0.0f) ? 0.0f : _9282;
                                        float _9285 = 0.16666667163372039794921875f * _9278;
                                        float _9287 = (_9278 == 0.0f) ? 0.0f : _9285;
                                        float _9298 = (-0.0f) - _9271;
                                        float _9299 = mad(_9252, _9183, _9298);
                                        uint _9300 = asuint(_9299);
                                        float _9301 = abs(_9271);
                                        uint _9303 = asuint(_9301);
                                        float _9309 = (((_9303 | _9300) & 2147483647u) == 0u) ? asfloat(_9303 & _9300) : max(_9301, _9299);
                                        float _9310 = mad(_8870, _9309, _9264);
                                        float _9311 = _8870 * _9309;
                                        float _9315 = ((_8870 == 0.0f) || (_9309 == 0.0f)) ? 0.0f : _9311;
                                        float _9320 = mad(_9216, _9271, _9310) - abs(heap_Texture2D_float4(_9243).SampleLevel(_53, float2(mad(_9216, _9222, _9209), mad(_9216, _9225, _9213)), 0.0f).x);
                                        float _9322 = mad(_9230, _9271, _9310) - abs(heap_Texture2D_float4(_9243).SampleLevel(_53, float2(mad(_9230, _9222, _9209), mad(_9230, _9225, _9213)), 0.0f).x);
                                        bool _9324 = abs(_9320) < _9315;
                                        bool _9326 = abs(_9322) < _9315;
                                        uint _9329 = (_2170 ? _9324 : (_8991 && _9324)) ? 0u : 1065353216u;
                                        float _9330 = asfloat(_9329);
                                        float _9331 = 0.100000001490116119384765625f * _9330;
                                        float _9336 = mad(_9260, _9271, _9310) - abs(heap_Texture2D_float4(_9243).SampleLevel(_53, float2(mad(_9260, _9222, _9209), mad(_9260, _9225, _9213)), 0.0f).x);
                                        uint _9340 = (_2170 ? _9326 : (_8991 && _9326)) ? asuint((_9330 == 0.0f) ? 0.0f : _9331) : _9329;
                                        bool _9342 = abs(_9336) < _9315;
                                        float _9344 = mad(_9267, _9271, _9310) - abs(heap_Texture2D_float4(_9243).SampleLevel(_53, float2(mad(_9267, _9222, _9209), mad(_9267, _9225, _9213)), 0.0f).x);
                                        float _9345 = mad(_9284, _9271, _9310);
                                        float _9347 = asfloat(_9340);
                                        float _9348 = 0.20000000298023223876953125f * _9347;
                                        uint _9355 = (_2170 ? _9342 : (_8991 && _9342)) ? asuint((_9347 == 0.0f) ? 0.0f : _9348) : _9340;
                                        bool _9357 = abs(_9344) < _9315;
                                        float _9359 = _9345 - abs(heap_Texture2D_float4(_9243).SampleLevel(_53, float2(mad(_9284, _9222, _9209), mad(_9284, _9225, _9213)), 0.0f).x);
                                        float _9360 = asfloat(_9355);
                                        float _9361 = 0.300000011920928955078125f * _9360;
                                        float _9366 = mad(_9287, _9271, _9310) - abs(heap_Texture2D_float4(_9243).SampleLevel(_53, float2(mad(_9287, _9222, _9209), mad(_9287, _9225, _9213)), 0.0f).x);
                                        uint _9369 = (_2170 ? _9357 : (_8991 && _9357)) ? asuint((_9360 == 0.0f) ? 0.0f : _9361) : _9355;
                                        bool _9371 = abs(_9359) < _9315;
                                        float _9372 = asfloat(_9369);
                                        float _9373 = 0.4000000059604644775390625f * _9372;
                                        uint _9379 = (_2170 ? _9371 : (_8991 && _9371)) ? asuint((_9372 == 0.0f) ? 0.0f : _9373) : _9369;
                                        bool _9381 = abs(_9366) < _9315;
                                        float _9382 = asfloat(_9379);
                                        float _9383 = 0.5f * _9382;
                                        _9390 = (_2170 ? _9381 : (_8991 && _9381)) ? asuint((_9382 == 0.0f) ? 0.0f : _9383) : _9379;
                                        _9391 = asuint(_9345);
                                        _9392 = asuint(_9222);
                                        _9393 = asuint(_9225);
                                    }
                                    float _9394 = abs(_8990);
                                    uint _9396 = asuint(_9394);
                                    float _9429 = 1.0f / ((((1036831949u | _9396) & 2147483647u) == 0u) ? asfloat(1036831949u & _9396) : max(0.100000001490116119384765625f, _9394));
                                    float _9430 = _8989 - _2712;
                                    uint _9431 = asuint(_9430);
                                    float _9433 = mad(0.20000000298023223876953125f, _9429, _2712) + _2722;
                                    float _9435 = _9433 + _2712;
                                    float _9436 = _9430 - _9433;
                                    uint _9437 = asuint(_9436);
                                    // site 3 (console E 0x3af8, X 0x46a8): structure view 0, flags v15 (_2699, per lane: 0x224 or 0x2a4), mask 0xc0,
                                    // t min v18 (_2712, the value site 1's t min has), t max v79 (_9430); origin v70, v71, v72 (_485, _483, _487); direction v73, v74, v75
                                    // (_8974, _8969, _8979).
                                    float3 site3_origin = float3(_485, _483, _487);
                                    float3 site3_direction = float3(_8974, _8969, _8979);
                                    float site3_tmin = (_2712 > 0.0f || isnan(_2712)) ? _2712 : 0.0f;
                                    float site3_tmax = _9430;
                                    bool site3_hit = false;
                                    uint site3_contribution = 0u;
                                    uint site3_geometry = 0u;
                                    uint site3_count = 0u;
                                    if ((site3_tmin <= site3_tmax) && !any(isnan(site3_origin)) && !any(isnan(site3_direction)))
                                    {
                                        RayDesc site3_ray = {site3_origin, site3_tmin, site3_direction, site3_tmax};
                                        RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> site3_q;
                                        site3_q.TraceRayInline(scene0, _2699, 192u, site3_ray);
                                        while (site3_q.Proceed())
                                        {
                                            // The title's stop (console 0x3b08 and 0x421c count, 0x45dc compares): the
                                            // walk goes on while the count is below 0xffff.
                                            site3_count = site3_count + 1u;
                                            if (!(site3_count < 65535u))
                                            {
                                                site3_q.Abort();
                                                break;
                                            }
                                            // No candidate body: the walk commits a non-opaque triangle the culls keep as it commits an opaque one.
                                            if (site3_q.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE)
                                            {
                                                site3_q.CommitNonOpaqueTriangleHit();
                                            }
                                        }
                                        site3_hit = site3_q.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
                                        if (site3_hit)
                                        {
                                            site3_contribution = site3_q.CommittedInstanceContributionToHitGroupIndex();
                                            site3_geometry = site3_q.CommittedGeometryIndex();
                                        }
                                    }
                                    // At X: v19 (triangle) and v20 (instance) 1 on a hit, else 0; v36 (the count) the
                                    // loop's count, which the code after takes past 0xfffe as shadowed (0x46ac). The
                                    // other registers the walk writes are given their values at E: the code after X
                                    // reads them only as the walk of site 4 does.
                                    uint _12157 = site3_hit ? 1u : 0u;
                                    uint _12158 = site3_hit ? 1u : 0u;
                                    uint _12159 = site3_count;
                                    uint _12160 = 0u;
                                    uint _12161 = _8651;
                                    bool _17020 = _17017;
                                    bool _16454 = true;
                                    uint _16585;
                                    uint _16587;
                                    uint _16589;
                                    uint _16591;
                                    bool _17025;
                                    bool _17044;
                                    if (_16454)
                                    {
                                        bool _12162 = 0u != _12157;
                                        bool _12163 = 65534u < _12159;
                                        uint _12318;
                                        uint _12319;
                                        if (_12162 ? false : (!_12163))
                                        {
                                            _12318 = 4294967295u;
                                            _12319 = 0u;
                                        }
                                        else
                                        {
                                            // 0x4710 instance +52: the committed hit's contribution; 0x4738 instance +60 (base 0) and 0x4768 triangle +48,
                                            // >> 8: its geometry index.
                                            bool _12181 = 0u != _12158;
                                            uint _12217 = site3_contribution;
                                            uint _12316;
                                            if (_12162 ? (!_12181) : true)
                                            {
                                                _12316 = 0u;
                                            }
                                            else
                                            {
                                                _12316 = site3_geometry;
                                            }
                                            _12318 = _12316 + (16383u & asuint(asfloat(_12217)));
                                            _12319 = 4294967295u;
                                        }
                                        uint _15236;
                                        bool _16464;
                                        bool _17024;
                                        if (4294967295u == _12319)
                                        {
                                            _15236 = _12318;
                                            _17024 = _17020;
                                            _16464 = true;
                                        }
                                        else
                                        {
                                            // site 4 (console E 0x4828, X 0x53d8): structure view 1, flags v15 (_2699, per lane: 0x224 or 0x2a4), mask 0xc0,
                                            // t min v16 (_9435), t max v17 (_9436); origin v70, v71, v72 (_485, _483, _487); direction v73, v74, v75
                                            // (_8974, _8969, _8979).
                                            float3 site4_origin = float3(_485, _483, _487);
                                            float3 site4_direction = float3(_8974, _8969, _8979);
                                            float site4_tmin = (_9435 > 0.0f || isnan(_9435)) ? _9435 : 0.0f;
                                            float site4_tmax = _9436;
                                            bool site4_hit = false;
                                            uint site4_contribution = 0u;
                                            uint site4_geometry = 0u;
                                            uint site4_count = 0u;
                                            if ((site4_tmin <= site4_tmax) && !any(isnan(site4_origin)) && !any(isnan(site4_direction)))
                                            {
                                                RayDesc site4_ray = {site4_origin, site4_tmin, site4_direction, site4_tmax};
                                                RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_FRONT_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> site4_q;
                                                site4_q.TraceRayInline(scene1, _2699, 192u, site4_ray);
                                                while (site4_q.Proceed())
                                                {
                                                    // The title's stop (console 0x4838 and 0x4f4c count, 0x530c
                                                    // compares): the walk goes on while the count is below 0xffff.
                                                    site4_count = site4_count + 1u;
                                                    if (!(site4_count < 65535u))
                                                    {
                                                        site4_q.Abort();
                                                        break;
                                                    }
                                                    // No candidate body: the walk commits a non-opaque triangle the culls keep as it commits an opaque one.
                                                    if (site4_q.CandidateType() == CANDIDATE_NON_OPAQUE_TRIANGLE)
                                                    {
                                                        site4_q.CommitNonOpaqueTriangleHit();
                                                    }
                                                }
                                                site4_hit = site4_q.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
                                                if (site4_hit)
                                                {
                                                    site4_contribution = site4_q.CommittedInstanceContributionToHitGroupIndex();
                                                    site4_geometry = site4_q.CommittedGeometryIndex();
                                                }
                                            }
                                            // At X: v19 (triangle) and v20 (instance) 1 on a hit, else 0; v35 (the
                                            // count) the loop's count, which the code after takes past 0xfffe as
                                            // shadowed (0x53dc).
                                            uint _15077 = site4_hit ? 1u : 0u;
                                            uint _15078 = site4_hit ? 1u : 0u;
                                            uint _15079 = site4_count;
                                            bool _17023 = _17020;
                                            bool _16466 = true;
                                            uint _16593;
                                            bool _17049;
                                            if (_16466)
                                            {
                                                bool _15080 = 0u != _15077;
                                                bool _15081 = 65534u < _15079;
                                                uint _16592;
                                                if (_15080 ? false : (!_15081))
                                                {
                                                    _16592 = _12318;
                                                }
                                                else
                                                {
                                                    // 0x5438 instance +52: the committed hit's contribution; 0x545c instance +60 (base 0) and 0x5490 triangle +48,
                                                    // >> 8: its geometry index.
                                                    bool _15099 = 0u != _15078;
                                                    uint _15135 = site4_contribution;
                                                    uint _15234;
                                                    if (_15080 ? (!_15099) : true)
                                                    {
                                                        _15234 = 0u;
                                                    }
                                                    else
                                                    {
                                                        _15234 = site4_geometry;
                                                    }
                                                    _16592 = _15234 + (16383u & asuint(asfloat(_15135)));
                                                }
                                                _16593 = _16592;
                                                _17049 = true;
                                            }
                                            else
                                            {
                                                _16593 = _743;
                                                _17049 = false;
                                            }
                                            _15236 = _16593;
                                            _17024 = _17023;
                                            _16464 = _17049;
                                        }
                                        uint _16584;
                                        uint _16586;
                                        uint _16588;
                                        uint _16590;
                                        bool _17043;
                                        if (_16464)
                                        {
                                            uint _15268;
                                            if (int(4294967295u) < int(_15236))
                                            {
                                                uint _15239 = (_15236 * 116u) + 4u;
                                                uint _15244 = asuint(asfloat(table_lists.Load<uint>((_8656 >> 2u) * 4 + 0)));
                                                uint _15252 = asuint(asfloat(view_shifts.Load<uint>((min((min(_15244, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                                uint _15253 = _15239 + _15252;
                                                uint _15256 = min(_15244, 999999u);
                                                _15268 = (1u == (1u & (asuint(asfloat(heap_ByteAddressBuffer(_15256).Load<uint>((min(((_15253 < _15252) ? _15239 : _15253), 2147483584u) >> 2u) * 4 + 0))) >> 4u))) ? 1056964608u : 0u;
                                            }
                                            else
                                            {
                                                _15268 = 1065353216u;
                                            }
                                            float _15269 = asfloat(_15268);
                                            float _15270 = asfloat(_9390);
                                            float _15271 = _15269 * _15270;
                                            uint _15280 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                                            uint _15288 = asuint(asfloat(view_shifts.Load<uint>((min((min(_15280, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                            uint _15289 = _8941 + _15288;
                                            uint _15292 = min(_15280, 999999u);
                                            uint _15300 = _8907 + 16u;
                                            uint _15301 = _15300 + _15288;
                                            uint _15305 = min(((_15301 < _15288) ? _15300 : _15301), 2147483584u) >> 2u;
                                            float3 _15315 = asfloat(uint3(heap_ByteAddressBuffer(_15292).Load<uint>(_15305 * 4 + 0), heap_ByteAddressBuffer(_15292).Load<uint>((_15305 + 1u) * 4 + 0), heap_ByteAddressBuffer(_15292).Load<uint>((_15305 + 2u) * 4 + 0)));
                                            float _15319 = _8939 * _8939;
                                            float _15324 = sqrt(mad(_8940, _8940, mad(_8938, _8938, (_8939 == 0.0f) ? 0.0f : _15319)));
                                            uint _15325 = 2147483647u & asuint(asfloat(heap_ByteAddressBuffer(_15292).Load<uint>((min(((_15289 < _15288) ? _8941 : _15289), 2147483584u) >> 2u) * 4 + 0)));
                                            bool _15326 = 0.0f == _15315.x;
                                            bool _15327 = 0.0f == _15315.y;
                                            bool _15328 = 0.0f == _15315.z;
                                            uint _15423;
                                            if (_15326 && (_15327 && _15328))
                                            {
                                                _15423 = _15325;
                                            }
                                            else
                                            {
                                                uint _15331 = _8907 + 44u;
                                                uint _15336 = asuint(asfloat(table_lists.Load<uint>((_888 >> 2u) * 4 + 0)));
                                                uint _15344 = asuint(asfloat(view_shifts.Load<uint>((min((min(_15336, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                                                uint _15345 = _15331 + _15344;
                                                uint _15348 = min(_15336, 999999u);
                                                float _15354 = asfloat(heap_ByteAddressBuffer(_15348).Load<uint>((min(((_15345 < _15344) ? _15331 : _15345), 2147483584u) >> 2u) * 4 + 0));
                                                float _15355 = abs(_15354);
                                                float _15357 = 1.0f - _15355;
                                                bool _15358 = !(0.0f <= _15354);
                                                float _15360 = sqrt(_15357);
                                                float _15361 = mad(_15355, mad(_15355, mad(_15355, -0.0187292993068695068359375f, 0.074261002242565155029296875f), -0.212114393711090087890625f), 1.570728778839111328125f);
                                                float _15362 = _15360 * _15361;
                                                float _15364 = (-0.0f) - _15360;
                                                float _15371 = asfloat((_15326 ? (_15327 ? (_15328 ? false : _15358) : _15358) : _15358) ? asuint(mad(_15364, _15361, 3.1415927410125732421875f)) : asuint(_15362));
                                                float _15372 = 0.15915493667125701904296875f * _15371;
                                                float _15376 = (-0.0f) - trunc((_15371 == 0.0f) ? 0.0f : _15372);
                                                float _15377 = mad(_15371, 0.15915493667125701904296875f, _15376);
                                                bool _15379 = 0.785398185253143310546875f < _15371;
                                                float _15384 = _15377 - round(_15377);
                                                float _15386 = (_15377 == 0.0f) ? _15377 : _15384;
                                                float _15387 = _15386 * 6.283185482025146484375f;
                                                uint _15393 = (_15326 ? (_15327 ? (_15328 ? false : _15379) : _15379) : _15379) ? asuint((abs(_15386) == 0.5f) ? 0.0f : sin(_15387)) : asuint(_15377);
                                                bool _15394 = !_15379;
                                                bool _15397 = _15326 ? (_15327 ? (_15328 ? false : _15394) : _15394) : _15394;
                                                float _15398 = asfloat(_15393);
                                                float _15400 = _15398 - round(_15398);
                                                float _15402 = (_15398 == 0.0f) ? _15398 : _15400;
                                                float _15403 = _15402 * 6.283185482025146484375f;
                                                float _15411 = 1.0f / asfloat(_15397 ? asuint((abs(_15402) == 0.25f) ? 0.0f : cos(_15403)) : _15393);
                                                float _15412 = _15411 * 0.5f;
                                                float _15415 = asfloat(_15397 ? asuint(_15412) : _15393);
                                                float _15416 = asfloat(_15325);
                                                float _15417 = _15415 * _15416;
                                                _15423 = asuint(((_15415 == 0.0f) || (_15416 == 0.0f)) ? 0.0f : _15417);
                                            }
                                            uint _15428 = asuint(asfloat(table_lists.Load<uint>((_727 >> 2u) * 4 + 0)));
                                            bool _15430 = (_15428 >> 31u) != 0u;
                                            uint _15434 = min((_15430 ? 606783u : _15428), 999999u);
                                            float _15445 = 0.60000002384185791015625f * _15324;
                                            float _15448 = (-1.0f) + (((_15269 == 0.0f) || (_15270 == 0.0f)) ? 0.0f : _15271);
                                            float _15449 = 1.0f / ((_15324 == 0.0f) ? 0.0f : _15445);
                                            float _15451 = (-0.0f) - asfloat(uint3(_743, _743, heap_ByteAddressBuffer(_15434).Load<uint>(((min(((_15430 ? (_15428 << 4u) : 0u) + 160u), 2147483584u) >> 2u) + 2u) * 4 + 0))).z;
                                            float _15452 = mad(asfloat(_15423), _15449, _15451);
                                            float _15453 = 40.0f * _15452;
                                            float _15456 = clamp((_15452 == 0.0f) ? 0.0f : _15453, 0.0f, 1.0f);
                                            float _15457 = _15456 * _15456;
                                            float _15459 = (_15456 == 0.0f) ? 0.0f : _15457;
                                            float _15460 = (-2.0f) * _15456;
                                            float _15461 = _15460 + 3.0f;
                                            float _15463 = _15459 * _15448;
                                            float _15468 = mad(((_15459 == 0.0f) || (_15448 == 0.0f)) ? 0.0f : _15463, _15461, 1.0f);
                                            float _15469 = _15468 + _8897;
                                            float _15471 = _15468 * _8950;
                                            _16584 = asuint(_15461);
                                            _16586 = asuint(_8951);
                                            _16588 = asuint(_15469);
                                            _16590 = asuint(((_15468 == 0.0f) || (_8950 == 0.0f)) ? 0.0f : _15471);
                                            _17043 = true;
                                        }
                                        else
                                        {
                                            _16584 = _743;
                                            _16586 = _743;
                                            _16588 = _743;
                                            _16590 = _743;
                                            _17043 = false;
                                        }
                                        _16585 = _16584;
                                        _16587 = _16586;
                                        _16589 = _16588;
                                        _16591 = _16590;
                                        _17025 = _17024;
                                        _17044 = _17043;
                                    }
                                    else
                                    {
                                        _16585 = _743;
                                        _16587 = _743;
                                        _16589 = _743;
                                        _16591 = _743;
                                        _17025 = _17020;
                                        _17044 = false;
                                    }
                                    _15477 = _16585;
                                    _15478 = _16587;
                                    _15479 = _16589;
                                    _15480 = _16591;
                                    _17026 = _17025;
                                    _16452 = _17044;
                                }
                                else
                                {
                                    _15477 = _8646;
                                    _15478 = _1480;
                                    _15479 = asuint(_8897);
                                    _15480 = 0u;
                                    _17026 = _17017;
                                    _16452 = true;
                                }
                                uint _16572;
                                uint _16575;
                                uint _16578;
                                uint _16581;
                                bool _17032;
                                if (_16452)
                                {
                                    float _15482 = asfloat(_15480) + (((_8897 == 0.0f) || (_8900 == 0.0f)) ? 0.0f : _8901);
                                    _16572 = _15477;
                                    _16575 = asuint(_15482);
                                    _16578 = _15479;
                                    _16581 = _15478;
                                    _17032 = true;
                                }
                                else
                                {
                                    _16572 = _743;
                                    _16575 = _743;
                                    _16578 = _743;
                                    _16581 = _743;
                                    _17032 = false;
                                }
                                _16573 = _16572;
                                _16576 = _16575;
                                _16579 = _16578;
                                _16582 = _16581;
                                _17027 = _17026;
                                _17033 = _17032;
                            }
                            else
                            {
                                _16573 = _743;
                                _16576 = _743;
                                _16579 = _743;
                                _16582 = _743;
                                _17027 = _17017;
                                _17033 = false;
                            }
                            _16574 = _16573;
                            _16577 = _16576;
                            _16580 = _16579;
                            _16583 = _16582;
                            _17028 = _17027;
                            _17034 = _17033;
                        }
                        else
                        {
                            _16574 = _743;
                            _16577 = _743;
                            _16580 = _743;
                            _16583 = _743;
                            _17028 = _17013;
                            _17034 = false;
                        }
                        _15484 = _16574;
                        _15485 = _16577;
                        _15486 = _16580;
                        _15487 = _16583;
                        _17029 = _17028;
                        _16422 = _17034;
                    }
                    else
                    {
                        _15484 = asuint(_1224);
                        _15485 = 0u;
                        _15486 = 0u;
                        _15487 = 1065353216u;
                        _17029 = _17010;
                        _16422 = true;
                    }
                    uint _16569;
                    bool _17006;
                    if (_16422)
                    {
                        float _15488 = asfloat(_1477);
                        uint _15492 = ((0.02500000037252902984619140625f > _283) && ((4294967295u == _2022) && (4294967295u == _2023))) ? 0u : 1065353216u;
                        bool _15493 = _2065 && (0.0f < _15488);
                        float _15495 = _15488 - asfloat(_15487);
                        float _15498 = 1.0f / _15488;
                        float _15507 = asfloat(_15493 ? asuint(mad(asfloat(_15493 ? asuint(_15495) : _15492), asfloat(_15486), asfloat(_15485))) : _15485);
                        float _15508 = asfloat(_15493 ? asuint(_15498) : _15484);
                        float _15509 = _15507 * _15508;
                        _16569 = _15493 ? asuint(clamp(((_15507 == 0.0f) || (_15508 == 0.0f)) ? 0.0f : _15509, 0.0f, 1.0f)) : _15492;
                        _17006 = true;
                    }
                    else
                    {
                        _16569 = _743;
                        _17006 = false;
                    }
                    _16570 = _16569;
                    _17007 = _17006;
                    _17030 = _17029;
                }
                _16571 = _16570;
                _17008 = _17007;
                _16416 = _17030;
            }
            else
            {
                _16571 = _743;
                _17008 = false;
                _16416 = _17010;
            }
            if (_16416)
            {
                return;
            }
            _15517 = _16571;
            _16414 = _17008;
        }
        else
        {
            _15517 = 1065353216u;
            _16414 = true;
        }
        if (_16414)
        {
            heap_RWTexture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((_223 >> 2u) * 4 + 0))), 999999u))[uint2(_137, _139)] = asfloat(_15517).xxxx;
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
