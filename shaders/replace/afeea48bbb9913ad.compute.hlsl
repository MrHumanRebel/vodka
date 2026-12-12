// afeea48bbb9913ad, compute: CS_RTDistantShadowTraceLeakPlugTemporalUpsample4X32_Tiled, the distant
// shadow of a pixel quad: a short contact ray toward the light (site 1), then the far shadow ray in
// two parts, each with a candidate body for alpha-tested casters (sites 2 and 3), then the quad's
// temporal 4x upsample.
//
// The layer's translation of the console program (its DXIL decompiled), with its
// bindings restored as the translation makes them (README "Bindings": heap views through
// ResourceDescriptorHeap typed as the translation's handles, at the slots the translation reads
// from the table lists, t252 space1; user data b0 space0 16 dwords, immediate samplers s0 and s1,
// [WaveSize(32)] [numthreads(32, 1, 1)]) and these changes, each marked where it is:
// - the three walks of the console's ray-tracing structure, and the root load before each
//   (header +48), are host ray queries of structure views 0, 1 and 2, t248-t250 space1
//   (afeea48bbb9913ad.compute.views); the root loads are the constant 1;
// - the candidate bodies of sites 2 and 3 are the translation's code for them inside each query's
//   Proceed loop, their reads of the candidate's instance and triangle fields by address replaced
//   by the candidate's getters, their two v_readfirstlane reads by the lane's own value, the
//   alpha texture indexed non-uniformly;
// - the record test after site 2 reads the committed hit's fields from the query;
// - the candidate loops of sites 2 and 3 stop where their walks stop: the walk counts its passes per
//   lane and ends a lane with nothing committed when !(0xFFFF > count), a literal (site 2 v35 0x24FC,
//   site 3 v35 0x35F4); the loop counts its candidates and stops (Abort) at the same test. Neither X
//   reads the count (each path from it writes the register before any read), so a capped lane is a
//   miss to the code after.
//   A pass of the console's walk is a node visit and a pass of the candidate loop is a candidate,
//   and a ray has at most as many candidates as node visits: so the host's stop never ends a ray
//   the console would not have ended, and it may let one go on that the console would have ended.
//   Site 1's walk has the same cap (v35 0x14DC) and X1 counts a count > 0xFFFE as a hit (0x15D4),
//   but its query culls non-opaque triangles and has no candidate to count: its count is 0 at X1.
// - title memory by address (t254, u253), which only those read, is not bound, and the walks'
//   group-shared stack is gone.
// The rest is the translation as it came: every name is a number of the decompile.

static uint _15107;
static bool _15120;

struct BindlessCBV_1_1_1
{
    float4 _m0[4096];
};

ByteAddressBuffer _39 : register(t252, space1);
// A table's constant view, by its dword of the table's list (t252): with the top bit set its constants lie in
// the heap view (the raw view of the title's graphics heap as the card reads it in place, at the view heap
// slot after the null slot that ends the title's slots) at the offset in its low 28 bits times 16; otherwise
// the dword is the slot of a raw view that begins at them. Row `row` of them (16 bytes).
static const uint HEAP_VIEW_SLOT = 606783u;
float4 table_cbv(uint e, uint row)
{
    bool placed = (e >> 31u) != 0u;
    ByteAddressBuffer b = ResourceDescriptorHeap[min(placed ? HEAP_VIEW_SLOT : e, 999999u)];
    return asfloat(b.Load4((placed ? (e << 4u) : 0u) + (row << 4u)));
}
RWBuffer<float4> heap_rwbuf(uint i) { RWBuffer<float4> r = ResourceDescriptorHeap[i]; return r; }
RWTexture2D<float4> heap_rwtex2d(uint i) { RWTexture2D<float4> r = ResourceDescriptorHeap[i]; return r; }
// The host top levels of the structure views the three sites trace
// (afeea48bbb9913ad.compute.views): view C (table slot 1 +0xA0), P (+0x60), Q (+0x20).
RaytracingAccelerationStructure scene_c : register(t248, space1);
RaytracingAccelerationStructure scene_p : register(t249, space1);
RaytracingAccelerationStructure scene_q : register(t250, space1);

// The bytes (0, 4, 8 or 12) by which the raw view at each host view heap slot begins before the
// console's view (larp_shader::emit::SLOT_SHIFTS, t253 space1): added to every byte offset through a
// view from the heap, except where the sum passes 2^32, as the translation does.
ByteAddressBuffer view_shifts : register(t253, space1);
uint shifted(uint slot, uint off) { uint s = view_shifts.Load<uint>(min(slot, 2097151u) * 4); uint b = off + s; return b < s ? off : b; }
ByteAddressBuffer heap_srv_raw(uint i) { ByteAddressBuffer r = ResourceDescriptorHeap[i]; return r; }
Texture2D<float4> heap_tex2d(uint i) { Texture2D<float4> r = ResourceDescriptorHeap[i]; return r; }

cbuffer _50_52 : register(b0, space0)
{
    float4 _52_m0[4] : packoffset(c0);
};

SamplerState _55 : register(s0, space0);
SamplerState _56 : register(s1, space0);

static uint3 gl_WorkGroupID;
static uint gl_LocalInvocationIndex;
struct SPIRV_Cross_Input
{
    uint3 gl_WorkGroupID : SV_GroupID;
    uint gl_LocalInvocationIndex : SV_GroupIndex;
};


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
    uint4 _73 = asuint(_52_m0[1u]);
    uint _78 = WaveReadLaneFirst(gl_LocalInvocationIndex);
    uint _84 = (_78 & 4294967264u) + WaveGetLaneIndex();
    uint _89 = _73.y;
    uint _91 = (((_84 / 8u) % 4u) << 3u) + (_84 % 8u);
    uint _99 = min((((_89 + 64u) >> 5u) << 2u), 2147483584u);
    uint _107 = min(asuint(asfloat(_39.Load<uint>((_99 >> 2u) * 4 + 0))), 999999u);
    uint _111 = _91 >> 2u;
    uint _117 = ((gl_WorkGroupID.x + _73.w) << 1u) | ((_111 >> 2u) & 1u);
    uint _137 = (asuint(table_cbv(asuint(asfloat(_39.Load<uint>((min((((_89 + 352u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 0u)).x & 31u) << 3u;
    uint _147 = _73.x;
    uint4 _150 = asuint(_52_m0[2u]);
    uint _153 = _150.z;
    uint _154 = _150.w;
    uint4 _157 = asuint(_52_m0[3u]);
    uint _159 = _157.y;
    if (asuint(asfloat(heap_srv_raw(_107).Load<uint>(shifted(_107, (min((_137 | 4u), 2147483584u) >> 2u) * 4 + 0)))) > _117)
    {
        uint _166 = min(asuint(asfloat(_39.Load<uint>((_99 >> 2u) * 4 + 0))), 999999u);
        uint _178 = min((((_89 + 128u) >> 5u) << 2u), 2147483584u);
        uint _184 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
        uint _208 = min(68u, 2147483584u);
        float _213 = asfloat(heap_srv_raw(_184).Load<uint>(shifted(_184, (_208 >> 2u) * 4 + 0)));
        uint _214 = min(72u, 2147483584u);
        float _219 = asfloat(heap_srv_raw(_184).Load<uint>(shifted(_184, (_214 >> 2u) * 4 + 0)));
        uint _220 = min(76u, 2147483584u);
        float _225 = asfloat(heap_srv_raw(_184).Load<uint>(shifted(_184, (_220 >> 2u) * 4 + 0)));
        uint _226 = min(80u, 2147483584u);
        float _231 = asfloat(heap_srv_raw(_184).Load<uint>(shifted(_184, (_226 >> 2u) * 4 + 0)));
        float4 _234 = heap_rwbuf(min(asuint(asfloat(_39.Load<uint>((min((((_147 + 1920u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u))[min((asuint(asfloat(heap_srv_raw(_166).Load<uint>(shifted(_166, (min(_137, 2147483584u) >> 2u) * 4 + 0)))) + _117), 134217727u)];
        uint _236 = asuint(_234.x);
        uint _242 = ((_236 & 255u) << 4u) | (12u & (((_91 & 1u) | (6u & _111)) << 2u));
        uint _244 = (((_236 >> 8u) & 255u) << 4u) | (12u & (_91 << 1u));
        float _245 = float(_242);
        uint _246 = asuint(_245);
        float _247 = float(_244);
        uint _248 = asuint(_247);
        bool _249 = _213 > _245;
        bool _250 = _219 > _247;
        if (!(_249 ? (!_250) : true))
        {
            uint _258 = min((((_147 + 2240u) >> 5u) << 2u), 2147483584u);
            uint4 _269 = asuint(table_cbv(asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0))), 13u));
            uint _270 = _269.w;
            uint _272 = _270 >> 2u;
            uint _273 = _272 & 1u;
            uint _274 = (_270 + 1u) & 2u;
            uint _277 = (_270 << 1u) & 2u;
            uint _278 = _274 | _244;
            uint _280 = _277 | (_273 | _242);
            uint _282 = ((_272 + 1u) >> 1u) & 1u;
            uint _283 = _282 | _278;
            float _284 = float(_280);
            float _285 = float(_283);
            float _286 = 0.5f + _284;
            float _289 = 0.5f + _285;
            float _291 = _225 * _286;
            uint _292 = asuint(_291);
            float _293 = _231 * _289;
            uint _294 = asuint(_293);
            if (!((_213 <= _284) || ((_219 <= _285) || ((0.0f > _291) || (0.0f > _293)))))
            {
                uint _305 = min((((_89 + 224u) >> 5u) << 2u), 2147483584u);
                uint _311 = min(asuint(asfloat(_39.Load<uint>((_305 >> 2u) * 4 + 0))), 999999u);
                uint _315 = 4094u & _280;
                uint _317 = 1u | _280;
                uint _318 = 1u | _278;
                uint _323 = min((((_147 + 320u) >> 5u) << 2u), 2147483584u);
                uint _329 = min(asuint(asfloat(_39.Load<uint>((_323 >> 2u) * 4 + 0))), 999999u);
                uint _335 = min((((_147 + 800u) >> 5u) << 2u), 2147483584u);
                uint _338 = _236 >> 16u;
                float4 _344 = heap_tex2d(_311).Load(int3(uint2(_315, _278), 0u));
                float _347 = _344.x;
                uint _348 = asuint(_347);
                float4 _349 = heap_tex2d(_311).Load(int3(uint2(_317, _278), 0u));
                float _351 = _349.x;
                uint _352 = asuint(_351);
                float4 _353 = heap_tex2d(_311).Load(int3(uint2(_315, _318), 0u));
                float _355 = _353.x;
                uint _356 = asuint(_355);
                float4 _357 = heap_tex2d(_311).Load(int3(uint2(_317, _318), 0u));
                float _359 = _357.x;
                uint _360 = asuint(_359);
                uint _367 = asuint(asfloat(heap_srv_raw(_329).Load<uint>(shifted(_329, (min(1520u, 2147483584u) >> 2u) * 4 + 0))));
                uint _378 = _244 >> 1u;
                uint _381 = _242 >> 1u;
                bool _382 = 1u == (1u & (_367 ^ ((_278 ^ _280) >> 1u)));
                bool _387 = 6u == (6u & _338);
                uint _390 = (_249 && (_250 && _382)) ? 4286578687u : 2139095039u;
                uint _393 = 1u & (_338 >> 13u);
                uint _397 = (_249 && (_250 && (8192u == (8196u & _338)))) ? 1014350479u : 1020054733u;
                uint _404 = (_249 && (_250 && (0.0f == _347))) ? _390 : _348;
                uint _408 = (_249 && (_250 && (0.0f == _351))) ? _390 : _352;
                float _410 = asfloat(_408);
                float _411 = asfloat(_404);
                bool _412 = _410 > _411;
                bool _417 = _382 ? (!_412) : true;
                bool _419 = _382 ? false : (_410 < _411);
                uint _423 = _417 ? (_419 ? _408 : _404) : _408;
                uint _425 = _277 >> 1u;
                bool _426 = _425 != 0u;
                uint _427 = _274 >> 1u;
                bool _428 = _427 != 0u;
                uint _429 = (_282 << 1u) | _273;
                uint _432 = (_249 && (_250 && (0.0f == _355))) ? _390 : _356;
                float _433 = asfloat(_432);
                float _434 = asfloat(_423);
                bool _435 = _433 > _434;
                bool _439 = _382 ? false : (_433 < _434);
                uint _444 = (_382 ? (!_435) : true) ? (_439 ? _432 : _423) : _432;
                uint _448 = (_249 && (_250 && (0.0f == _359))) ? _390 : _360;
                float _449 = asfloat(_448);
                float _450 = asfloat(_444);
                bool _451 = _449 > _450;
                bool _455 = _382 ? false : (_449 < _450);
                uint _456 = _455 ? 3u : ((_382 && _451) ? 3u : (_439 ? 2u : ((_382 && _435) ? 2u : (_419 ? 1u : (_417 ? 0u : ((_382 && _412) ? 1u : _393))))));
                uint _524;
                uint _525;
                uint _526;
                uint _527;
                uint _528;
                if (_429 != _456)
                {
                    float _465 = 1.0f / abs(asfloat((_382 ? (!_451) : true) ? (_455 ? _448 : _444) : _448));
                    float _480 = (-0.0f) - abs(asfloat((_249 && (_250 && (_429 == 3u))) ? _360 : ((_249 && (_250 && (_429 == 2u))) ? _356 : ((_249 && (_250 && (_429 == 1u))) ? _352 : _348))));
                    bool _485 = abs(mad(_480, _465, 1.0f)) >= asfloat(_397);
                    uint _490 = _485 ? ((_456 & 1u) | _315) : _280;
                    uint _493 = _485 ? ((_485 ? (_456 >> 1u) : _292) | _278) : _283;
                    float _501 = 0.5f + asfloat(_485 ? asuint(float(_490)) : _292);
                    float _505 = 0.5f + asfloat(_485 ? asuint(float(_493)) : _294);
                    float _508 = asfloat(_485 ? asuint(_501) : _292);
                    float _509 = _225 * _508;
                    float _516 = asfloat(_485 ? asuint(_505) : _294);
                    float _517 = _231 * _516;
                    _524 = _485 ? asuint(((_225 == 0.0f) || (_508 == 0.0f)) ? 0.0f : _509) : _292;
                    _525 = _490;
                    _526 = _493;
                    _527 = _485 ? asuint(((_231 == 0.0f) || (_516 == 0.0f)) ? 0.0f : _517) : _294;
                    _528 = _485 ? _456 : _429;
                }
                else
                {
                    _524 = _292;
                    _525 = _280;
                    _526 = _283;
                    _527 = _294;
                    _528 = _429;
                }
                float4 _537 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_147 + 1664u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_525, _526), 0u));
                float _539 = _537.y;
                float _540 = _537.z;
                float _541 = _537.w;
                uint _553 = asuint(heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_335 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_525, _526), 0u)).y);
                uint _560 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
                uint _562 = min(8u, 2147483584u);
                float _566 = asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_562 >> 2u) * 4 + 0)));
                uint _567 = min(12u, 2147483584u);
                uint _572 = min(16u, 2147483584u);
                uint _577 = min(20u, 2147483584u);
                uint _583 = min(24u, 2147483584u);
                uint _589 = min(28u, 2147483584u);
                uint _595 = min(32u, 2147483584u);
                uint _601 = min(36u, 2147483584u);
                uint _607 = (8192u & _338) >> 13u;
                uint _608 = min(40u, 2147483584u);
                uint _614 = min(44u, 2147483584u);
                uint _620 = min(48u, 2147483584u);
                uint _630 = min((((_89 + 384u) >> 5u) << 2u), 2147483584u);
                uint _636 = asuint(asfloat(_39.Load<uint>((_630 >> 2u) * 4 + 0)));
                uint4 _640 = asuint(table_cbv(_636, 0u));
                uint _643 = _640.z;
                uint4 _646 = asuint(table_cbv(_636, 1u));
                uint _649 = _646.z;
                float _655 = mad(asfloat(_527), -2.0f, 1.0f);
                uint4 _659 = asuint(table_cbv(_636, 2u));
                uint _662 = _659.z;
                float _671 = asfloat(_649);
                float _672 = 0.0f - _671;
                uint _673 = asuint(_672);
                float _674 = asfloat(_662);
                float _675 = 0.0f - _674;
                float _677 = 255.0f * _539;
                float _681 = 255.0f * _540;
                float _684 = 255.0f * _541;
                float _688 = mad(asfloat(_524), 2.0f, -1.0f);
                float _691 = asfloat(_643);
                float _692 = 0.0f - _691;
                float _697 = mad(asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_572 >> 2u) * 4 + 0))), _688, mad(asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_577 >> 2u) * 4 + 0))), _655, asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_583 >> 2u) * 4 + 0)))));
                uint _699 = (uint((_540 == 0.0f) ? 0.0f : _681) << 8u) | uint((_539 == 0.0f) ? 0.0f : _677);
                float _708 = mad(0.0004884005174972116947174072265625f, float(4095u & _699), -1.0f);
                float _710 = mad(0.0004884005174972116947174072265625f, float((((uint((_541 == 0.0f) ? 0.0f : _684) << 16u) | _699) >> 12u) & 4095u), -1.0f);
                float _712 = 1.0f - abs(_708);
                float _715 = _712 - abs(_710);
                float _716 = asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_567 >> 2u) * 4 + 0))) + 1.0f;
                float _717 = (-0.0f) - _715;
                float _724 = clamp(((asuint(_717) & 2147483647u) == 0u) ? _717 : max(_717, _717), 0.0f, 1.0f);
                float _726 = _716 - asfloat((_249 && (_250 && (3u == _528))) ? _360 : ((_249 && (_250 && (2u == _528))) ? _356 : ((_249 && (_250 && (1u == _528))) ? _352 : _348)));
                uint _728 = WaveReadLaneFirst(asuint(_692));
                float _731 = (-0.0f) - _724;
                float _734 = 1.0f / _726;
                float _735 = mad(asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_608 >> 2u) * 4 + 0))), _688, mad(_655, asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_614 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_620 >> 2u) * 4 + 0)))));
                uint _736 = WaveReadLaneFirst(asuint(_675));
                float _737 = ((_249 && (_250 && (0.0f <= _710))) ? _731 : _724) + _710;
                uint _742 = 7u & _553;
                float _744 = _737 * _737;
                bool _745 = _737 == 0.0f;
                float _747 = ((_249 && (_250 && (0.0f <= _708))) ? _731 : _724) + _708;
                uint _749 = 3u & _553;
                float _751 = mad(asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_589 >> 2u) * 4 + 0))), _688, mad(asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_595 >> 2u) * 4 + 0))), _655, asfloat(heap_srv_raw(_560).Load<uint>(shifted(_560, (_601 >> 2u) * 4 + 0)))));
                float _757 = _566 * _734;
                float _761 = ((_566 == 0.0f) || (_734 == 0.0f)) ? 0.0f : _757;
                float _762 = rsqrt(mad(_715, _715, mad(_747, _747, _745 ? 0.0f : _744)));
                uint _763 = asuint(_762);
                float _768 = (-0.0f) - _761;
                float _769 = (_249 && (_250 && ((2u == _742) || ((1u == _749) || (1u == (1u & (_553 >> 6u))))))) ? _768 : _761;
                uint _770 = asuint(_769);
                float _772 = abs(_769);
                float _773 = _772 * _697;
                bool _774 = _772 == 0.0f;
                float _777 = (_774 || (_697 == 0.0f)) ? 0.0f : _773;
                float _778 = _747 * _762;
                bool _780 = _762 == 0.0f;
                float _782 = ((_747 == 0.0f) || _780) ? 0.0f : _778;
                float _784 = _737 * _762;
                float _786 = (_745 || _780) ? 0.0f : _784;
                float _788 = _772 * _751;
                bool _789 = _751 == 0.0f;
                float _791 = (_774 || _789) ? 0.0f : _788;
                float _792 = _772 * _735;
                float _795 = (_774 || (_735 == 0.0f)) ? 0.0f : _792;
                float _796 = _762 * _715;
                float _799 = (_780 || (_715 == 0.0f)) ? 0.0f : _796;
                uint _938;
                if (_387)
                {
                    uint _808 = asuint(asfloat(_39.Load<uint>((_630 >> 2u) * 4 + 0)));
                    uint4 _812 = asuint(table_cbv(_808, 13u));
                    uint4 _818 = asuint(table_cbv(_808, 14u));
                    uint4 _824 = asuint(table_cbv(_808, 15u));
                    uint4 _830 = asuint(table_cbv(_808, 9u));
                    uint4 _836 = asuint(table_cbv(_808, 10u));
                    uint4 _842 = asuint(table_cbv(_808, 11u));
                    float _845 = asfloat(_640.x);
                    float _846 = _845 * _777;
                    bool _848 = _777 == 0.0f;
                    float _851 = asfloat(_640.y);
                    float _852 = _851 * _777;
                    float _861 = mad(asfloat(_659.x), _795, mad(asfloat(_646.x), _791, ((_845 == 0.0f) || _848) ? 0.0f : _846));
                    float _863 = mad(asfloat(_659.y), _795, mad(asfloat(_646.y), _791, ((_851 == 0.0f) || _848) ? 0.0f : _852));
                    float _882 = abs(mad(asfloat(_830.x), _861, asfloat(_812.x)));
                    float _883 = abs(mad(asfloat(_830.y), _863, asfloat(_812.y)));
                    uint _885 = asuint(_882);
                    uint _886 = asuint(_883);
                    float _892 = (((_885 | _886) & 2147483647u) == 0u) ? asfloat(_885 & _886) : max(_882, _883);
                    float _894 = abs(mad(asfloat(_842.x), _861, asfloat(_824.x)));
                    float _895 = abs(mad(asfloat(_842.y), _863, asfloat(_824.y)));
                    uint _897 = asuint(_894);
                    uint _898 = asuint(_895);
                    float _904 = (((_897 | _898) & 2147483647u) == 0u) ? asfloat(_897 & _898) : max(_894, _895);
                    float _906 = abs(mad(asfloat(_836.x), _861, asfloat(_818.x)));
                    float _907 = abs(mad(asfloat(_836.y), _863, asfloat(_818.y)));
                    uint _909 = asuint(_906);
                    uint _910 = asuint(_907);
                    float _916 = (((_909 | _910) & 2147483647u) == 0u) ? asfloat(_909 & _910) : max(_906, _907);
                    uint _919 = asuint(_892) | asuint(_916);
                    float _923 = ((_919 & 2147483647u) == 0u) ? asfloat(_919) : min(_892, _916);
                    uint _926 = asuint(_923) | asuint(_904);
                    _938 = uint(_249 && (_250 && ((-1.0f) < mad(((_926 & 2147483647u) == 0u) ? asfloat(_926) : min(_923, _904), 16.666667938232421875f, -7.0f))));
                }
                else
                {
                    _938 = ((_338 & 65535u) >> 2u) & 1u;
                }
                float _950 = asfloat(2147483647u & _770);
                float _951 = 8.0f * _950;
                bool _953 = _950 == 0.0f;
                float _954 = _953 ? 0.0f : _951;
                bool _955 = 1u != _749;
                float _956 = asfloat(asuint(table_cbv(asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0))), 13u)).x);
                float _957 = _956 * _954;
                float _961 = ((_956 == 0.0f) || (_954 == 0.0f)) ? 0.0f : _957;
                uint _962 = asuint(_961);
                float4 _971 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_147 + 960u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_525, _526), 0u));
                float _973 = _971.w;
                float _982 = (((953267991u | _962) & 2147483647u) == 0u) ? asfloat(953267991u & _962) : max(9.9999997473787516355514526367188e-05f, _961);
                float _983 = 255.0f * _973;
                uint _987 = 31u & uint((_973 == 0.0f) ? 0.0f : _983);
                bool _988 = 5u != _987;
                bool _989 = 5u == _987;
                bool _992 = 1u < (4294967293u + _742);
                bool _993 = _989 && _992;
                bool _994 = _955 && _993;
                float _995 = _786 * _672;
                bool _996 = _786 == 0.0f;
                bool _997 = _672 == 0.0f;
                float _1002 = asfloat(_728);
                float _1007 = asfloat(_736);
                bool _1018 = _249 && (_250 && (_955 && (_989 && (_992 && (0.0f > asfloat(_994 ? asuint(mad(_1007, _799, asfloat(_994 ? asuint(mad(_1002, _782, asfloat(_994 ? asuint((_996 || _997) ? 0.0f : _995) : _763))) : _763))) : _763))))));
                float _1019 = (-0.0f) - _782;
                uint _1022 = _994 ? asuint(_1018 ? _1019 : _782) : asuint(_782);
                float _1023 = (-0.0f) - _786;
                uint _1026 = _994 ? asuint(_1018 ? _1023 : _786) : asuint(_786);
                float _1027 = (-0.0f) - _799;
                uint _1030 = _994 ? asuint(_1018 ? _1027 : _799) : asuint(_799);
                bool _1033 = 3u != _742;
                bool _1034 = 0u != _607;
                bool _1036 = _1033 ? (!_1034) : true;
                uint _3913;
                uint _3914;
                uint _3915;
                uint _3916;
                uint _3917;
                bool _14994;
                bool _15361;
                if (_955 ? (_988 ? _1036 : (_989 ? (_992 ? _1036 : true) : true)) : (_988 ? _1036 : true))
                {
                    _3913 = 1065353216u;
                    _3914 = 0u;
                    _3915 = _607;
                    _3916 = 0u;
                    _3917 = 0u;
                    _15361 = false;
                    _14994 = true;
                }
                else
                {
                    bool _1042 = _1033 && _1034;
                    // The root load (header +48 of view C, console 0x870) is the constant 1: the root
                    // test's skip is gone, and an empty top level gives a miss through the query.
                    uint _1108 = 1u;
                    bool _1109 = int(_1108) > int(0u);
                    bool _1111 = _1033 && (_1034 && _1109);
                    bool _1118 = _249 && (_250 && (_955 ? (_988 ? _1111 : (_989 && (_992 && _1111))) : (_988 && _1111)));
                    uint4 _1119 = WaveActiveBallot(_1118);
                    uint _1120 = _1119.x;
                    bool _1121 = !_1109;
                    uint _3898;
                    uint _3899;
                    uint _3900;
                    uint _3901;
                    bool _14996;
                    bool _15360;
                    if (_955 ? (_988 ? _1121 : (_989 ? (_992 ? _1121 : true) : true)) : (_988 ? _1121 : true))
                    {
                        _3898 = 0u;
                        _3899 = 0u;
                        _3900 = 0u;
                        _3901 = 0u;
                        _15360 = false;
                        _14996 = true;
                    }
                    else
                    {
                        float _1127 = 0.03125f * _982;
                        bool _1134 = _1033 && (_1034 && (0u == (_994 ? uint(_1018) : 0u)));
                        float _1145 = 1.0f / _1002;
                        uint _1146 = asuint(_1145);
                        float _1147 = asfloat((_249 && (_250 && (_955 ? (_988 ? _1134 : (_989 && (_992 && _1134))) : (_988 && _1134)))) ? asuint((_982 == 0.0f) ? 0.0f : _1127) : 1036831949u);
                        float _1149 = mad(_1147, asfloat(_1026), _791);
                        float _1151 = _1149 * _1149;
                        bool _1152 = _1149 == 0.0f;
                        float _1156 = 0.5f + float((3u & (_526 + _525)) & 255u);
                        float _1158 = mad(_1147, asfloat(_1022), _777);
                        float _1160 = mad(_1147, asfloat(_1030), _795);
                        float _1161 = mad(_1156, 0.0003124999930150806903839111328125f, 0.00124999997206032276153564453125f);
                        float _1165 = _950 * _1161;
                        float _1168 = (_953 || (_1161 == 0.0f)) ? 0.0f : _1165;
                        float _1170 = _1158 * _1168;
                        bool _1172 = _1168 == 0.0f;
                        float _1175 = rsqrt(mad(_1160, _1160, mad(_1158, _1158, _1152 ? 0.0f : _1151)));
                        float _1176 = _1149 * _1168;
                        float _1179 = _1160 * _1168;
                        float _1183 = (-0.0f) - (((_1160 == 0.0f) || _1172) ? 0.0f : _1179);
                        float _1184 = mad(_1183, _1175, _1160);
                        float _1185 = 1.0f / _1007;
                        float _1187 = (-0.0f) - (((_1158 == 0.0f) || _1172) ? 0.0f : _1170);
                        float _1188 = mad(_1187, _1175, _1158);
                        float _1189 = (-0.0f) - ((_1152 || _1172) ? 0.0f : _1176);
                        float _1190 = mad(_1189, _1175, _1149);
                        // Site 1, the contact ray (console 0x830-0x15B8):
                        // its walk W1 as a host ray query of structure view 0 (t248: view C, table +0xA0). The
                        // ray as W1's node tests take it: origin v24 v30 v32 (_1188 _1190 _1184, 0x8D8-0x93C),
                        // direction v41 v63 v44 = -(s10, s14, s18) (_728 _672 _736, the negated light
                        // direction; copied into W1 at 0x9C0-0x9C4), t min 0 (the triangle test takes
                        // 0 <= t < t max, 0x13C4-0x13D4), t max v36 = 20 (0x94C). Flags 0x84:
                        // ACCEPT_FIRST_HIT_AND_END_SEARCH (a commit sets the lane's action to 0, 0x13D8) and
                        // CULL_NON_OPAQUE (only a candidate whose opacity, triangle +48 bit 0 | instance
                        // flags & 12 >> 2, is 1 is taken, 0x1364-0x139C; no body). No cull of faces: the
                        // cull multiplier is 0 (0x108C). Instance mask 0x10 (instance +48 bit 28, 0xBDC).
                        // A lane traces where no component of the ray is NaN.
                        // Outputs at X1: v33 (_3898, committed triangle pointer) committed ? 1 : 0, which the
                        // code after X1 tests (& 4, != 0); v35 (_3899, the iteration count, > 0xFFFE counts
                        // as shadowed at 0x15D4) 0, as the query has no candidate to count (the header);
                        // v36 (_3900) the committed t, else 20 (not read after
                        // X1); _3901, a word of W1's 64-bit address arithmetic, 0 at E: 0. Both are carried
                        // on unchanged (_3916, _3917, _7215, _7216, _10668, _10735) and read by no code that
                        // is left but the last arm of the select _11917, which is never taken (it needs
                        // _11884 false, which makes the arm before it true).
                        // v8, the shadow value, is also W1's wave-stack register: X1's code (kept) writes it
                        // for every lane of the site, hit ? 0 : 1.0 (0x15E8). Lanes outside the site keep
                        // the 1.0 they got at 0x818 (_3913 = 1.0 above), as the translation gives them; on
                        // the console the stack's v_writelane writes (0x864-0x880 before E, and in W1)
                        // ignore EXEC and leave stack words in lanes 0-7 and 12-14 of such lanes.
                        float3 rq1_origin = float3(_1188, _1190, _1184);
                        float3 rq1_direction = float3(asfloat(_728), _672, asfloat(_736));
                        bool rq1_hit = false;
                        float rq1_t = 0.0f;
                        if (!any(isnan(rq1_origin)) && !any(isnan(rq1_direction)))
                        {
                            RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_NON_OPAQUE | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> rq1;
                            RayDesc rq1_ray = { rq1_origin, 0.0f, rq1_direction, 20.0f };
                            rq1.TraceRayInline(scene_c, RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_NON_OPAQUE, 0x10u, rq1_ray);
                            while (rq1.Proceed())
                            {
                            }
                            rq1_hit = rq1.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
                            rq1_t = rq1.CommittedRayT();
                        }
                        _3898 = rq1_hit ? 1u : 0u;
                        _3899 = 0u;
                        _3900 = rq1_hit ? asuint(rq1_t) : 1101004800u;
                        _3901 = 0u;
                        // (the translation's loop cap of 4096 passes ends a lane; the query has none)
                        _15360 = false;
                        _14996 = true;
                    }
                    uint _15279;
                    uint _15280;
                    uint _15281;
                    uint _15282;
                    uint _15283;
                    bool _15371;
                    if (_14996)
                    {
                        bool _3910 = (65534u < _3899) || (0u != ((0u != _3898) ? ((4u > (4u & _3898)) ? 1u : 2u) : 0u));
                        _15279 = _3910 ? 0u : 1065353216u;
                        _15280 = uint(_3910);
                        _15281 = 1u;
                        _15282 = _3900;
                        _15283 = _3901;
                        _15371 = true;
                    }
                    else
                    {
                        _15279 = _15107;
                        _15280 = _15107;
                        _15281 = _15107;
                        _15282 = _15107;
                        _15283 = _15107;
                        _15371 = false;
                    }
                    _3913 = _15279;
                    _3914 = _15280;
                    _3915 = _15281;
                    _3916 = _15282;
                    _3917 = _15283;
                    _15361 = _15360;
                    _14994 = _15371;
                }
                bool _14992;
                if (_14994)
                {
                    bool _3918 = 0u != _938;
                    uint _10732;
                    uint _10733;
                    uint _10734;
                    uint _10735;
                    bool _10736;
                    bool _15012;
                    bool _15370;
                    if (_387 ? false : (!_3918))
                    {
                        _10732 = _3913;
                        _10733 = _938;
                        _10734 = _3915;
                        _10735 = _3917;
                        _10736 = false;
                        _15370 = _15361;
                        _15012 = true;
                    }
                    else
                    {
                        uint _3924 = min((((_147 + 256u) >> 5u) << 2u), 2147483584u);
                        float _3925 = asfloat(_1026);
                        float _3926 = _671 * _3925;
                        bool _3927 = _671 == 0.0f;
                        bool _3931 = _387 || _3918;
                        float _3937 = asfloat(_1022);
                        float _3939 = asfloat(_1030);
                        float _3941 = abs(mad(_674, _3939, mad(_691, _3937, (_3927 || (_3925 == 0.0f)) ? 0.0f : _3926)));
                        uint _3944 = asuint(_3941);
                        float _3958 = 1.0f / ((((1036831949u | _3944) & 2147483647u) == 0u) ? asfloat(1036831949u & _3944) : max(0.100000001490116119384765625f, _3941));
                        float _3959 = 0.25f * _982;
                        float _3962 = (_982 == 0.0f) ? 0.0f : _3959;
                        float _3964 = (-140.0f) + _950;
                        float _3968 = 0.20000000298023223876953125f * _3958;
                        float _3977 = 0.01666666753590106964111328125f * _3964;
                        float _3981 = clamp((_3964 == 0.0f) ? 0.0f : _3977, 0.0f, 1.0f);
                        // The root load (header +48 of view P, console 0x1698) is the constant 1.
                        uint _4019 = 1u;
                        float _4021 = _3981 * _3981;
                        float _4023 = (_3981 == 0.0f) ? 0.0f : _4021;
                        float _4024 = (-2.0f) * _3981;
                        float _4025 = _4024 + 3.0f;
                        uint _4034 = countbits((WaveGetLaneIndex() >= 32u) ? 4294967295u : ((1u << (WaveGetLaneIndex() & 31u)) - 1u));
                        float _4035 = (-5.0f) * _4023;
                        float _4039 = mad(-4096.0f, _674, mad(_3962, _3939, _795));
                        float _4041 = mad(-4096.0f, _671, mad(_3962, _3925, _791));
                        float _4042 = mad(-4096.0f, _691, mad(_3962, _3937, _777));
                        float _4045 = mad(0.25f, _982, (_3958 == 0.0f) ? 0.0f : _3968) + mad((_4023 == 0.0f) ? 0.0f : _4035, _4025, 8.5f);
                        bool _4046 = int(_4019) > int(0u);
                        bool _4050 = _249 && (_250 && (_387 ? _4046 : (_3918 && _4046)));
                        uint4 _4051 = WaveActiveBallot(_4050);
                        uint _4052 = _4051.x;
                        bool _4053 = !_4046;
                        // The committed hit's fields for the record test after X2.
                        uint rq2_contribution = 0u;
                        uint rq2_geometry = 0u;
                        uint _7213;
                        uint _7214;
                        uint _7215;
                        uint _7216;
                        bool _15014;
                        bool _15364;
                        if (_387 ? _4053 : (_3918 ? _4053 : true))
                        {
                            _7213 = 0u;
                            _7214 = 0u;
                            _7215 = _3916;
                            _7216 = _3917;
                            _15364 = _15361;
                            _15014 = true;
                        }
                        else
                        {
                            float _4056 = 1.0f / _674;
                            uint _4057 = asuint(_4056);
                            float _4058 = 4096.0f - _3962;
                            float _4061 = 1.0f / _671;
                            uint _4062 = asuint(_4061);
                            float _4063 = 1.0f / _691;
                            uint _4064 = asuint(_4063);
                            // Site 2 (console 0x160C-0x25D8): its walk W2 as a host ray query of structure view 1
                            // (t249: view P, table +0x60), with W2's candidate body kept. The ray as W2's node tests
                            // take it: origin v21 v22 v23 (_4042 _4041 _4039, 0x1670-0x16EC), direction v18 v19 v20
                            // = (s10, s14, s18) (_691 _671 _674), t min v28 = 0.25 v26 (_3962, 0x1658; the triangle
                            // test takes v28 <= t < v38, 0x2188-0x2190), t max v38 = 4096 - v28 (_4058, 0x1748).
                            // Flags 0x14: ACCEPT_FIRST_HIT_AND_END_SEARCH (a commit, opaque or by the body, sets the
                            // lane's action to 0, 0x23E0) and CULL_BACK_FACING_TRIANGLES (cull multiplier 1, 0x1E88;
                            // that 1 culls back faces is assumed). Opacity is live (triangle
                            // +48 bit 0 | instance flags & 12 >> 2, 0x21CC): no opacity flag, the host decides as
                            // D3D12 does, and an opaque candidate is committed by the query as W2 commits it without
                            // the body. Instance mask 0xA0 (instance +48 & 0xA0000000, 0x19D4). A lane traces where no
                            // component of the ray is NaN and t min < t max.
                            // The body (console C 0x21E0 to J 0x23DC; a1b2's: the hit record r = instance +52 &
                            // 0x3FFF + the triangle's geometry index; R[r] +4 bit 5 clear: commit when R[r] & 7 == 3;
                            // else the alpha test against R[r] +84) is the translation's code for it, with the walk's
                            // by-address reads of the candidate's fields (instance +52, +60, +48, triangle +48)
                            // replaced by the candidate's getters. A decision of -1 (v52) commits, and
                            // the commit ends the lane's search.
                            // Outputs at X2: v30 (_7213, committed triangle pointer) and v34 (_7214, committed
                            // instance pointer, s83 at the commit) committed ? 1 : 0, which the record test after X2
                            // tests (!= 0) and whose fields it reads, now from the committed hit's getters
                            // (rq2_contribution, rq2_geometry); _7215 and _7216, the words carried from site 1
                            // (_3901 above), their values at E.
                            float3 rq2_origin = float3(_4042, _4041, _4039);
                            float3 rq2_direction = float3(_691, _671, _674);
                            bool rq2_hit = false;
                            // Clamp the ray start to +0 but keep NaN for the ordered interval test.
                            float rq2_tmin = (_3962 > 0.0f || isnan(_3962)) ? _3962 : 0.0f;
                            if ((rq2_tmin < _4058) && !isnan(_3962) && !isnan(_4058) && !any(isnan(rq2_origin)) && !any(isnan(rq2_direction)))
                            {
                                uint rq2_count = 0u;
                                RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> rq2;
                                RayDesc rq2_ray = { rq2_origin, rq2_tmin, rq2_direction, _4058 };
                                rq2.TraceRayInline(scene_p, RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES, 0xA0u, rq2_ray);
                                while (rq2.Proceed())
                                {
                                    // The walk's stop: it counts its passes (v35) and ends the lane with nothing committed when
                                    // !(0xFFFF > count) (0x24FC); this loop counts its candidates and stops at the same test.
                                    rq2_count += 1u;
                                    if (!(65535u > rq2_count))
                                    {
                                        rq2.Abort();
                                        break;
                                    }
                                    if (rq2.CandidateType() != CANDIDATE_NON_OPAQUE_TRIANGLE)
                                    {
                                        continue;
                                    }
                                    // The candidate's t (v54), and the triangle test's conditions, which hold for
                                    // every candidate the query gives: t min <= t (_6524), t < t max (_6525), not
                                    // culled (_6527).
                                    float _6521 = rq2.CandidateTriangleRayT();
                                    bool _6524 = true;
                                    bool _6525 = true;
                                    bool _6527 = true;
                                    // instance +52 (console 0x2214): the candidate's contribution to the hit group index
                                    // (the instance flags << 24 above it, which the & 16383 below clears).
                                    uint _6582 = rq2.CandidateInstanceContributionToHitGroupIndex();
                                    // triangle +48 >> 8 (console 0x224C-0x2288, the triangle's address from instance +60): the
                                    // candidate's geometry index. The console reads it where the candidate's instance and
                                    // triangle pointers are not 0, which a candidate's are.
                                    uint _6685 = rq2.CandidateGeometryIndex();
                                    uint _6686 = _6685 + (16383u & asuint(asfloat(_6582)));
                                    uint _6687 = _6686 * 116u;
                                    uint _6695 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                    bool _6704 = 0u == (32u & asuint(asfloat(heap_srv_raw(_6695).Load<uint>(shifted(_6695, (min((_6687 + 4u), 2147483584u) >> 2u) * 4 + 0)))));
                                    uint _6724;
                                    if (_6704)
                                    {
                                        uint _6710 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                        _6724 = (_6524 && (_6525 && (_6527 && (3u == (7u & asuint(asfloat(heap_srv_raw(_6710).Load<uint>(shifted(_6710, (min(_6687, 2147483584u) >> 2u) * 4 + 0))))))))) ? 4294967295u : 0u;
                                    }
                                    else
                                    {
                                        _6724 = _6686;
                                    }
                                    uint _6998;
                                    if (_6704)
                                    {
                                        _6998 = _6724;
                                    }
                                    else
                                    {
                                        float _6735 = mad(_691, _6521, _4042);
                                        // instance +48 (console 0x230C): the candidate's InstanceID (the mask << 24 above it;
                                        // the body reads bits 0-22).
                                        uint _6770 = rq2.CandidateInstanceID();
                                        float _6777 = mad(_671, _6521, _4041);
                                        uint _6778 = ((_6770 >> 10u) & 8191u) * 68u;
                                        uint _6786 = min(asuint(asfloat(_39.Load<uint>((min((((_147 + 32u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u);
                                        float _6803 = mad(_674, _6521, _4039);
                                        uint _6804 = ((asuint(asfloat(heap_srv_raw(_6786).Load<uint>(shifted(_6786, (min((_6778 + 60u), 2147483584u) >> 2u) * 4 + 0)))) >> 16u) + (1023u & _6770)) << 5u;
                                        uint _6810 = min(asuint(asfloat(_39.Load<uint>((min((((_147 + 672u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u);
                                        // (the alpha texture: a bindless descriptor the console loads by scalar; lanes here may
                                        // sit in different candidates)
                                        Texture2D<float4> rq2_alpha = ResourceDescriptorHeap[NonUniformResourceIndex(min(min(((asuint(asfloat(heap_srv_raw(_6786).Load<uint>(shifted(_6786, (min((_6778 + 48u), 2147483584u) >> 2u) * 4 + 0)))) << 5u) >> 5u), 606782u), 999999u))];
                                        float4 _6873 = rq2_alpha.SampleLevel(_55, float2(mad(asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min(_6804, 2147483584u) >> 2u) * 4 + 0))), _6735, mad(asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 4u), 2147483584u) >> 2u) * 4 + 0))), _6777, mad(asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 8u), 2147483584u) >> 2u) * 4 + 0))), _6803, asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 12u), 2147483584u) >> 2u) * 4 + 0)))))), mad(asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 16u), 2147483584u) >> 2u) * 4 + 0))), _6735, mad(asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 20u), 2147483584u) >> 2u) * 4 + 0))), _6777, mad(asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 24u), 2147483584u) >> 2u) * 4 + 0))), _6803, asfloat(heap_srv_raw(_6810).Load<uint>(shifted(_6810, (min((_6804 + 28u), 2147483584u) >> 2u) * 4 + 0))))))), 0.0f);
                                        uint _6876 = asuint(_6873.x);
                                        uint _6880 = _6876 & 2147483647u;
                                        uint _6881 = _6880 - 939524096u;
                                        uint _6887 = ((_6881 + 4095u) + ((_6881 >> 13u) & 1u)) >> 13u;
                                        uint _6893 = _6880 >> 23u;
                                        uint _6895 = 126u - _6893;
                                        uint _6898 = (_6895 > 31u) ? 31u : _6895;
                                        uint _6904 = (_6893 == 0u) ? 0u : ((_6880 & 8388607u) | 8388608u);
                                        uint _6905 = _6904 >> _6898;
                                        uint _6906 = _6898 - 1u;
                                        uint _6929 = asuint(_6873.y);
                                        uint _6932 = _6929 & 2147483647u;
                                        uint _6933 = _6932 - 939524096u;
                                        uint _6938 = ((_6933 + 4095u) + ((_6933 >> 13u) & 1u)) >> 13u;
                                        uint _6943 = _6932 >> 23u;
                                        uint _6944 = 126u - _6943;
                                        uint _6946 = (_6944 > 31u) ? 31u : _6944;
                                        uint _6950 = (_6943 == 0u) ? 0u : ((_6932 & 8388607u) | 8388608u);
                                        uint _6951 = _6950 >> _6946;
                                        uint _6952 = _6946 - 1u;
                                        uint _6982 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                        uint _6990 = (((((_6880 > 2139095040u) ? (((_6880 >> 13u) & 1023u) | 32256u) : ((_6880 < 947912704u) ? (_6905 + (((_6904 >> _6906) & 1u) & (uint((_6904 & ((1u << _6906) - 1u)) != 0u) | (_6905 & 1u)))) : ((_6880 == 2139095040u) ? 31744u : ((_6887 >= 31744u) ? 31744u : _6887)))) | ((_6876 >> 16u) & 32768u)) | ((((_6932 > 2139095040u) ? (((_6932 >> 13u) & 1023u) | 32256u) : ((_6932 < 947912704u) ? (_6951 + (((_6950 >> _6952) & 1u) & (uint((_6950 & ((1u << _6952) - 1u)) != 0u) | (_6951 & 1u)))) : ((_6932 == 2139095040u) ? 31744u : ((_6938 >= 31744u) ? 31744u : _6938)))) | ((_6929 >> 16u) & 32768u)) << 16u)) >> 16u) & 65535u;
                                        _6998 = (_6524 && (_6525 && (_6527 && (spvUnpackHalf2x16(_6990).x >= asfloat(heap_srv_raw(_6982).Load<uint>(shifted(_6982, (min(((_6724 * 116u) + 84u), 2147483584u) >> 2u) * 4 + 0))))))) ? 4294967295u : 0u;
                                    }
                                    bool _7002 = _6524 && (_6525 && (_6527 && (4294967295u == _6998)));
                                    if (_7002)
                                    {
                                        rq2.CommitNonOpaqueTriangleHit();
                                        rq2.Abort();
                                    }
                                }
                                if (rq2.CommittedStatus() == COMMITTED_TRIANGLE_HIT)
                                {
                                    rq2_hit = true;
                                    rq2_contribution = rq2.CommittedInstanceContributionToHitGroupIndex();
                                    rq2_geometry = rq2.CommittedGeometryIndex();
                                }
                            }
                            _7213 = rq2_hit ? 1u : 0u;
                            _7214 = rq2_hit ? 1u : 0u;
                            _7215 = _3916;
                            _7216 = _3917;
                            _15364 = _15361;
                            _15014 = true;
                        }
                        uint _15108;
                        uint _15111;
                        uint _15114;
                        uint _15117;
                        bool _15121;
                        bool _15369;
                        bool _15377;
                        if (_15014)
                        {
                            uint _7478;
                            uint _7479;
                            if (0u != _7213)
                            {
                                // The committed hit's fields (console 0x2630 instance +52; 0x264C instance +60, the base
                                // of 0x267C triangle +48): its contribution to the hit group index (instance flags << 24
                                // above it, which the & 16383 below clears), and its geometry index (triangle +48 >> 8,
                                // read where the instance pointer v34 is not 0).
                                uint _7267 = rq2_contribution;
                                uint _7363 = (0u != _7214) ? rq2_geometry : 0u;
                                uint _7370 = min(asuint(asfloat(_39.Load<uint>((_323 >> 2u) * 4 + 0))), 999999u);
                                uint _7380 = (16383u & (_7363 + asuint(asfloat(_7267)))) * 116u;
                                uint _7387 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                uint _7475;
                                if (asuint(asfloat(heap_srv_raw(_7370).Load<uint>(shifted(_7370, (min(1808u, 2147483584u) >> 2u) * 4 + 0)))) == asuint(asfloat(heap_srv_raw(_7387).Load<uint>(shifted(_7387, (min((_7380 + 8u), 2147483584u) >> 2u) * 4 + 0)))))
                                {
                                    uint _7403 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                    uint _7410 = asuint(asfloat(heap_srv_raw(_7403).Load<uint>(shifted(_7403, (min((_7380 + 88u), 2147483584u) >> 2u) * 4 + 0))));
                                    uint _7415 = _7410 >> 9u;
                                    uint _7416 = _7410 >> 18u;
                                    float _7420 = float(510u & _7410);
                                    float _7427 = float(510u & _7415);
                                    float _7431 = exp2(float(int((_7410 >> 27u) - 24u)));
                                    float _7432 = asfloat((1u == (1u & _7410)) ? 3212836864u : 1065353216u);
                                    float _7433 = _7432 * _7420;
                                    float _7437 = ((_7432 == 0.0f) || (_7420 == 0.0f)) ? 0.0f : _7433;
                                    float _7440 = float(510u & _7416);
                                    float _7441 = asfloat((1u == (1u & _7415)) ? 3212836864u : 1065353216u);
                                    float _7442 = _7441 * _7427;
                                    float _7446 = ((_7441 == 0.0f) || (_7427 == 0.0f)) ? 0.0f : _7442;
                                    float _7448 = _7437 * _7431;
                                    bool _7450 = _7431 == 0.0f;
                                    float _7452 = ((_7437 == 0.0f) || _7450) ? 0.0f : _7448;
                                    float _7453 = _7446 * _7431;
                                    float _7456 = ((_7446 == 0.0f) || _7450) ? 0.0f : _7453;
                                    float _7457 = asfloat((1u == (1u & _7416)) ? 3212836864u : 1065353216u);
                                    float _7458 = _7457 * _7440;
                                    float _7462 = ((_7457 == 0.0f) || (_7440 == 0.0f)) ? 0.0f : _7458;
                                    float _7463 = _7452 * _7452;
                                    float _7466 = _7462 * _7431;
                                    float _7469 = ((_7462 == 0.0f) || _7450) ? 0.0f : _7466;
                                    _7475 = (sqrt(mad(_7469, _7469, mad(_7456, _7456, (_7452 == 0.0f) ? 0.0f : _7463))) > _961) ? 4294967295u : 0u;
                                }
                                else
                                {
                                    _7475 = 0u;
                                }
                                _7478 = uint(4294967295u == _7475);
                                _7479 = 4294967295u;
                            }
                            else
                            {
                                _7478 = 0u;
                                _7479 = 0u;
                            }
                            bool _7480 = 4294967295u == _7479;
                            uint _10686;
                            uint _10687;
                            uint _10688;
                            uint _10689;
                            uint _10690;
                            bool _15024;
                            bool _15368;
                            if (_7480)
                            {
                                _10686 = 953267991u;
                                _10687 = 953267991u;
                                _10688 = 0u;
                                _10689 = 953267991u;
                                _10690 = _7216;
                                _15368 = _15364;
                                _15024 = true;
                            }
                            else
                            {
                                float _7492 = 4096.0f - _4045;
                                uint _7493 = asuint(_7492);
                                // The root load (header +48 of view Q, console 0x281C) is the constant 1.
                                uint _7536 = 1u;
                                bool _7537 = int(_7536) > int(0u);
                                uint4 _7538 = WaveActiveBallot(_7537);
                                uint _7539 = _7538.x;
                                uint _10666;
                                uint _10667;
                                uint _10668;
                                bool _15026;
                                bool _15367;
                                if (_7537)
                                {
                                    float _7540 = 1.0f / _674;
                                    uint _7541 = asuint(_7540);
                                    float _7542 = 1.0f / _671;
                                    uint _7543 = asuint(_7542);
                                    float _7544 = 1.0f / _691;
                                    uint _7545 = asuint(_7544);
                                    // Site 3 (console 0x27B8-0x36C8), on site 2's lanes without a commit: its walk W3 as a
                                    // host ray query of structure view 2 (t250: view Q, table +0x20), with W3's candidate
                                    // body kept. The ray as W3's node tests take it: origin v21 v22 v23 (_4042 _4041 _4039),
                                    // direction v18 v19 v20 = (s10, s14, s18) (_691 _671 _674), t min v27 (_4045, site 2's
                                    // setup at 0x1708; the triangle test takes v27 <= t < v25, 0x3288-0x3290), t max
                                    // v25 = 4096 - v27 (_7492, 0x280C). Flags 0x14 (a commit ends the lane, 0x34E0; cull
                                    // multiplier 1, 0x2F8C, assumed to cull back faces as at site 2), opacity live, mask
                                    // 0xA0 (0x2AD4). A lane traces where no component of the ray is NaN and t min < t max.
                                    // The body (console C 0x32E0 to J 0x34DC) is site 2's, compiled again; the translation's
                                    // code for it, the field reads replaced as at site 2. A decision of -1 (v51) commits.
                                    // Outputs at X3: v25 (_10666) the committed t, else its value at E (the code after X3
                                    // reads it as the hit position origin + v25 dir, 0x3700-0x3708, on hit lanes); v30
                                    // (_10667, committed triangle pointer) committed ? 1 : 0, tested by & 4 and != 0
                                    // (0x36C8, 0x36D8); _10668, the word carried from site 1, its value at E.
                                    float3 rq3_origin = float3(_4042, _4041, _4039);
                                    float3 rq3_direction = float3(_691, _671, _674);
                                    bool rq3_hit = false;
                                    float rq3_t = 0.0f;
                                    float rq3_tmin = (_4045 > 0.0f || isnan(_4045)) ? _4045 : 0.0f;
                                    if ((rq3_tmin < _7492) && !isnan(_4045) && !isnan(_7492) && !any(isnan(rq3_origin)) && !any(isnan(rq3_direction)))
                                    {
                                        uint rq3_count = 0u;
                                        RayQuery<RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> rq3;
                                        RayDesc rq3_ray = { rq3_origin, rq3_tmin, rq3_direction, _7492 };
                                        rq3.TraceRayInline(scene_q, RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES, 0xA0u, rq3_ray);
                                        while (rq3.Proceed())
                                        {
                                            // The walk's stop: it counts its passes (v35) and ends the lane with nothing committed when
                                            // !(0xFFFF > count) (0x35F4); this loop counts its candidates and stops at the same test.
                                            rq3_count += 1u;
                                            if (!(65535u > rq3_count))
                                            {
                                                rq3.Abort();
                                                break;
                                            }
                                            if (rq3.CandidateType() != CANDIDATE_NON_OPAQUE_TRIANGLE)
                                            {
                                                continue;
                                            }
                                            // The candidate's t (v53), and the triangle test's conditions, which hold for
                                            // every candidate the query gives (_10000, _10001, _10003).
                                            float _9997 = rq3.CandidateTriangleRayT();
                                            bool _10000 = true;
                                            bool _10001 = true;
                                            bool _10003 = true;
                                            // instance +52 (console 0x3314): the candidate's contribution to the hit group index
                                            // (the instance flags << 24 above it, which the & 16383 below clears).
                                            uint _10057 = rq3.CandidateInstanceContributionToHitGroupIndex();
                                            // triangle +48 >> 8 (console 0x334C-0x3388, the triangle's address from instance +60): the
                                            // candidate's geometry index. The console reads it where the candidate's instance and
                                            // triangle pointers are not 0, which a candidate's are.
                                            uint _10159 = rq3.CandidateGeometryIndex();
                                            uint _10160 = _10159 + (16383u & asuint(asfloat(_10057)));
                                            uint _10161 = _10160 * 116u;
                                            uint _10168 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                            bool _10177 = 0u == (32u & asuint(asfloat(heap_srv_raw(_10168).Load<uint>(shifted(_10168, (min((_10161 + 4u), 2147483584u) >> 2u) * 4 + 0)))));
                                            uint _10197;
                                            if (_10177)
                                            {
                                                uint _10183 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                                _10197 = (_10000 && (_10001 && (_10003 && (3u == (7u & asuint(asfloat(heap_srv_raw(_10183).Load<uint>(shifted(_10183, (min(_10161, 2147483584u) >> 2u) * 4 + 0))))))))) ? 4294967295u : 0u;
                                            }
                                            else
                                            {
                                                _10197 = _10160;
                                            }
                                            uint _10457;
                                            if (_10177)
                                            {
                                                _10457 = _10197;
                                            }
                                            else
                                            {
                                                float _10207 = mad(_691, _9997, _4042);
                                                // instance +48 (console 0x340C): the candidate's InstanceID (the mask << 24 above it;
                                                // the body reads bits 0-22).
                                                uint _10242 = rq3.CandidateInstanceID();
                                                float _10247 = mad(_671, _9997, _4041);
                                                uint _10248 = ((_10242 >> 10u) & 8191u) * 68u;
                                                uint _10256 = min(asuint(asfloat(_39.Load<uint>((min((((_147 + 32u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u);
                                                float _10273 = mad(_674, _9997, _4039);
                                                uint _10274 = ((asuint(asfloat(heap_srv_raw(_10256).Load<uint>(shifted(_10256, (min((_10248 + 60u), 2147483584u) >> 2u) * 4 + 0)))) >> 16u) + (1023u & _10242)) << 5u;
                                                uint _10280 = min(asuint(asfloat(_39.Load<uint>((min((((_147 + 672u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u);
                                                // (the alpha texture: a bindless descriptor the console loads by scalar; lanes here may
                                                // sit in different candidates)
                                                Texture2D<float4> rq3_alpha = ResourceDescriptorHeap[NonUniformResourceIndex(min(min(((asuint(asfloat(heap_srv_raw(_10256).Load<uint>(shifted(_10256, (min((_10248 + 48u), 2147483584u) >> 2u) * 4 + 0)))) << 5u) >> 5u), 606782u), 999999u))];
                                                float4 _10342 = rq3_alpha.SampleLevel(_55, float2(mad(asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min(_10274, 2147483584u) >> 2u) * 4 + 0))), _10207, mad(asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 4u), 2147483584u) >> 2u) * 4 + 0))), _10247, mad(asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 8u), 2147483584u) >> 2u) * 4 + 0))), _10273, asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 12u), 2147483584u) >> 2u) * 4 + 0)))))), mad(asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 16u), 2147483584u) >> 2u) * 4 + 0))), _10207, mad(asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 20u), 2147483584u) >> 2u) * 4 + 0))), _10247, mad(asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 24u), 2147483584u) >> 2u) * 4 + 0))), _10273, asfloat(heap_srv_raw(_10280).Load<uint>(shifted(_10280, (min((_10274 + 28u), 2147483584u) >> 2u) * 4 + 0))))))), 0.0f);
                                                uint _10345 = asuint(_10342.x);
                                                uint _10348 = _10345 & 2147483647u;
                                                uint _10349 = _10348 - 939524096u;
                                                uint _10354 = ((_10349 + 4095u) + ((_10349 >> 13u) & 1u)) >> 13u;
                                                uint _10359 = _10348 >> 23u;
                                                uint _10360 = 126u - _10359;
                                                uint _10362 = (_10360 > 31u) ? 31u : _10360;
                                                uint _10366 = (_10359 == 0u) ? 0u : ((_10348 & 8388607u) | 8388608u);
                                                uint _10367 = _10366 >> _10362;
                                                uint _10368 = _10362 - 1u;
                                                uint _10389 = asuint(_10342.y);
                                                uint _10392 = _10389 & 2147483647u;
                                                uint _10393 = _10392 - 939524096u;
                                                uint _10398 = ((_10393 + 4095u) + ((_10393 >> 13u) & 1u)) >> 13u;
                                                uint _10403 = _10392 >> 23u;
                                                uint _10404 = 126u - _10403;
                                                uint _10406 = (_10404 > 31u) ? 31u : _10404;
                                                uint _10410 = (_10403 == 0u) ? 0u : ((_10392 & 8388607u) | 8388608u);
                                                uint _10411 = _10410 >> _10406;
                                                uint _10412 = _10406 - 1u;
                                                uint _10441 = min(asuint(asfloat(_39.Load<uint>((_3924 >> 2u) * 4 + 0))), 999999u);
                                                uint _10449 = (((((_10348 > 2139095040u) ? (((_10348 >> 13u) & 1023u) | 32256u) : ((_10348 < 947912704u) ? (_10367 + (((_10366 >> _10368) & 1u) & (uint((_10366 & ((1u << _10368) - 1u)) != 0u) | (_10367 & 1u)))) : ((_10348 == 2139095040u) ? 31744u : ((_10354 >= 31744u) ? 31744u : _10354)))) | ((_10345 >> 16u) & 32768u)) | ((((_10392 > 2139095040u) ? (((_10392 >> 13u) & 1023u) | 32256u) : ((_10392 < 947912704u) ? (_10411 + (((_10410 >> _10412) & 1u) & (uint((_10410 & ((1u << _10412) - 1u)) != 0u) | (_10411 & 1u)))) : ((_10392 == 2139095040u) ? 31744u : ((_10398 >= 31744u) ? 31744u : _10398)))) | ((_10389 >> 16u) & 32768u)) << 16u)) >> 16u) & 65535u;
                                                _10457 = (_10000 && (_10001 && (_10003 && (spvUnpackHalf2x16(_10449).x >= asfloat(heap_srv_raw(_10441).Load<uint>(shifted(_10441, (min(((_10197 * 116u) + 84u), 2147483584u) >> 2u) * 4 + 0))))))) ? 4294967295u : 0u;
                                            }
                                            bool _10461 = _10000 && (_10001 && (_10003 && (4294967295u == _10457)));
                                            if (_10461)
                                            {
                                                rq3.CommitNonOpaqueTriangleHit();
                                                rq3.Abort();
                                            }
                                        }
                                        rq3_hit = rq3.CommittedStatus() == COMMITTED_TRIANGLE_HIT;
                                        rq3_t = rq3.CommittedRayT();
                                    }
                                    _10666 = rq3_hit ? asuint(rq3_t) : _7493;
                                    _10667 = rq3_hit ? 1u : 0u;
                                    _10668 = _7216;
                                    _15367 = _15364;
                                    _15026 = true;
                                }
                                else
                                {
                                    _10666 = _7493;
                                    _10667 = 0u;
                                    _10668 = _7216;
                                    _15367 = _15364;
                                    _15026 = true;
                                }
                                uint _15122;
                                uint _15123;
                                uint _15124;
                                uint _15125;
                                uint _15126;
                                bool _15381;
                                if (_15026)
                                {
                                    bool _10674 = 0u != ((0u != _10667) ? ((4u > (4u & _10667)) ? 1u : 2u) : 0u);
                                    float _10676 = asfloat(_10666);
                                    _15122 = _10674 ? asuint(mad(_674, _10676, _4039)) : 953267991u;
                                    _15123 = _10674 ? asuint(mad(_671, _10676, _4041)) : 953267991u;
                                    _15124 = uint(_10674);
                                    _15125 = _10674 ? asuint(mad(_691, _10676, _4042)) : 953267991u;
                                    _15126 = _10668;
                                    _15381 = true;
                                }
                                else
                                {
                                    _15122 = _15107;
                                    _15123 = _15107;
                                    _15124 = _15107;
                                    _15125 = _15107;
                                    _15126 = _15107;
                                    _15381 = false;
                                }
                                _10686 = _15122;
                                _10687 = _15123;
                                _10688 = _15124;
                                _10689 = _15125;
                                _10690 = _15126;
                                _15368 = _15367;
                                _15024 = _15381;
                            }
                            uint _15106;
                            uint _15110;
                            uint _15113;
                            uint _15116;
                            bool _15119;
                            bool _15376;
                            if (_15024)
                            {
                                bool _10691 = 0u != _10688;
                                bool _10692 = !_7480;
                                uint _15105;
                                uint _15109;
                                uint _15112;
                                uint _15115;
                                if (_10691 ? false : _10692)
                                {
                                    _15105 = _3913;
                                    _15109 = _7478;
                                    _15112 = _10686;
                                    _15115 = _10690;
                                }
                                else
                                {
                                    bool _10695 = (0u == _10688) ? false : _10692;
                                    bool _10697 = _10691 ? _10695 : (_7480 && _10695);
                                    float _10698 = asfloat(_10689);
                                    float _10699 = _10698 * _10698;
                                    float _10704 = asfloat(_10687);
                                    float _10709 = asfloat(_10686);
                                    float _10719 = (-200.0f) + asfloat(_10697 ? asuint(sqrt(asfloat(_10697 ? asuint(mad(_10709, _10709, asfloat(_10697 ? asuint(mad(_10704, _10704, asfloat(_10697 ? asuint((_10698 == 0.0f) ? 0.0f : _10699) : 0u))) : 0u))) : 0u))) : 0u);
                                    float _10723 = asfloat(_10697 ? asuint(_10719) : 0u);
                                    float _10724 = (-0.01666666753590106964111328125f) * _10723;
                                    _15105 = _10697 ? asuint(clamp((_10723 == 0.0f) ? 0.0f : _10724, 0.0f, 1.0f)) : 0u;
                                    _15109 = _7478;
                                    _15112 = _10686;
                                    _15115 = _10690;
                                }
                                _15106 = _15105;
                                _15110 = _15109;
                                _15113 = _15112;
                                _15116 = _15115;
                                _15119 = true;
                                _15376 = true;
                            }
                            else
                            {
                                _15106 = _15107;
                                _15110 = _15107;
                                _15113 = _15107;
                                _15116 = _15107;
                                _15119 = _15120;
                                _15376 = false;
                            }
                            _15108 = _15106;
                            _15111 = _15110;
                            _15114 = _15113;
                            _15117 = _15116;
                            _15121 = _15119;
                            _15369 = _15368;
                            _15377 = _15376;
                        }
                        else
                        {
                            _15108 = _15107;
                            _15111 = _15107;
                            _15114 = _15107;
                            _15117 = _15107;
                            _15121 = _15120;
                            _15369 = _15364;
                            _15377 = false;
                        }
                        _10732 = _15108;
                        _10733 = _15111;
                        _10734 = _15114;
                        _10735 = _15117;
                        _10736 = _15121;
                        _15370 = _15369;
                        _15012 = _15377;
                    }
                    if (_15012)
                    {
                        uint _10743 = (!_10736) ? uint(_249 && (_250 && (_10736 ? false : (0u == _10734)))) : _10733;
                        uint _10789;
                        if (0u == _10743)
                        {
                            uint _15104;
                            if (asuint(table_cbv(asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0))), 13u)).y != 0u)
                            {
                                _15104 = 0u;
                            }
                            else
                            {
                                uint4 _10771 = asuint(table_cbv(asuint(asfloat(_39.Load<uint>((min((((_89 + 448u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 16u));
                                float _10775 = asfloat(_10771.x);
                                float _10776 = asfloat(_10771.y) - _10775;
                                float _10777 = _950 - _10775;
                                float _10778 = 1.0f / _10776;
                                float _10779 = _10777 * _10778;
                                _15104 = uint(int(mad(12.0f, clamp(((_10777 == 0.0f) || (_10778 == 0.0f)) ? 0.0f : _10779, 0.0f, 1.0f), 4.0f)));
                            }
                            _10789 = _15104;
                        }
                        else
                        {
                            _10789 = 0u;
                        }
                        float _10790 = float(int(_10789));
                        uint _10791 = asuint(_10790);
                        uint _10815;
                        if (1u == _393)
                        {
                            uint _10806 = ((1u & (asuint(table_cbv(asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0))), 14u)).y >> 1u)) == 1u) ? 0u : 1065353216u;
                            uint _10809 = _10806 | _10791;
                            _10815 = asuint(((_10809 & 2147483647u) == 0u) ? asfloat(_10809) : min(asfloat(_10806), _10790));
                        }
                        else
                        {
                            _10815 = _10791;
                        }
                        uint _10821 = min(asuint(asfloat(_39.Load<uint>((_305 >> 2u) * 4 + 0))), 999999u);
                        uint _10836 = 1u | _242;
                        uint _10837 = 1u | _244;
                        float _10838 = _751 * _786;
                        uint _10846 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
                        uint _10884 = 1u & _367;
                        bool _10886 = _10884 == 1u;
                        float _10887 = asfloat(_397);
                        float _10888 = 0.0350000001490116119384765625f - _10887;
                        uint _10894 = (WaveGetLaneIndex() & 3u) << 1u;
                        uint _10898 = WaveGetLaneIndex() & 4294967292u;
                        uint _10899 = _10898 | ((177u >> _10894) & 3u);
                        uint _10900 = WaveReadLaneAt(_770, _10899);
                        float _10902 = 1.0f - abs(mad(_735, _799, mad(_697, _782, (_789 || _996) ? 0.0f : _10838)));
                        float4 _10903 = heap_tex2d(_10821).Load(int3(uint2(_242, _244), 0u));
                        float _10905 = _10903.x;
                        uint _10906 = asuint(_10905);
                        float4 _10907 = heap_tex2d(_10821).Load(int3(uint2(_10836, _244), 0u));
                        float _10909 = _10907.x;
                        uint _10910 = asuint(_10909);
                        float4 _10911 = heap_tex2d(_10821).Load(int3(uint2(_242, _10837), 0u));
                        float _10913 = _10911.x;
                        uint _10914 = asuint(_10913);
                        float4 _10915 = heap_tex2d(_10821).Load(int3(uint2(_10836, _10837), 0u));
                        float _10917 = _10915.x;
                        uint _10918 = asuint(_10917);
                        uint _10921 = (_249 && (_250 && _10886)) ? 4286578687u : 2139095039u;
                        float _10922 = _10902 * _10902;
                        float _10924 = (_10902 == 0.0f) ? 0.0f : _10922;
                        uint _10928 = _10898 | ((27u >> _10894) & 3u);
                        uint _10929 = WaveReadLaneAt(_10732, _10928);
                        uint _10935 = WaveReadLaneAt(_10732, _10899);
                        bool _10937 = _249 && (_250 && (3u == (7u & asuint(heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_335 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_525, _526), 0u)).y))));
                        uint _10938 = uint(_10937);
                        uint _10940 = _10937 ? 1092616192u : asuint(mad(5.0f, _10924, 1.0f));
                        float _10944 = mad(asfloat(_10937 ? 1065353216u : asuint(_10924)), _10888, _10887);
                        uint _10946 = WaveReadLaneAt(_10938, _10899) | _10938;
                        uint _10947 = WaveReadLaneAt(_770, _10928);
                        uint _10951 = _10898 | ((78u >> _10894) & 3u);
                        uint _10952 = WaveReadLaneAt(_770, _10951);
                        uint _10955 = (_249 && (_250 && (0.0f == _10905))) ? _10921 : _10906;
                        uint _10957 = WaveReadLaneAt(_10946, _10951);
                        uint _10960 = (_249 && (_250 && (0.0f == _10909))) ? _10921 : _10910;
                        uint _10962 = WaveReadLaneAt(_10732, _10951);
                        float _10963 = asfloat(_10960);
                        float _10964 = asfloat(_10955);
                        bool _10965 = _10963 > _10964;
                        bool _10966 = 0u != (_10946 | _10957);
                        bool _10971 = _10886 ? (!_10965) : true;
                        bool _10973 = _10886 ? false : (_10963 < _10964);
                        uint _10976 = _10971 ? (_10973 ? _10960 : _10955) : _10960;
                        uint _10980 = (_249 && (_250 && (0.0f == _10913))) ? _10921 : _10914;
                        float _10981 = asfloat(_10980);
                        float _10982 = asfloat(_10976);
                        bool _10983 = _10981 > _10982;
                        bool _10987 = _10886 ? false : (_10981 < _10982);
                        uint _10992 = (_10886 ? (!_10983) : true) ? (_10987 ? _10980 : _10976) : _10980;
                        uint _10996 = (_249 && (_250 && (0.0f == _10917))) ? _10921 : _10918;
                        float _10997 = asfloat(_10996);
                        float _10998 = asfloat(_10992);
                        bool _10999 = _10997 > _10998;
                        bool _11003 = _10886 ? false : (_10997 < _10998);
                        uint _11004 = _11003 ? 3u : ((_10886 && _10999) ? 3u : (_10987 ? 2u : ((_10886 && _10983) ? 2u : (_10973 ? 1u : (_10971 ? 0u : ((_10886 && _10965) ? 1u : asuint(_10888)))))));
                        uint _11044;
                        uint _11045;
                        uint _11046;
                        uint _11047;
                        uint _11048;
                        if (0u != _11004)
                        {
                            float _11012 = 1.0f / abs(asfloat((_10886 ? (!_10999) : true) ? (_11003 ? _10996 : _10992) : _10996));
                            float _11014 = (-0.0f) - abs(_10905);
                            float _11015 = mad(_11014, _11012, 1.0f);
                            bool _11018 = abs(_11015) >= _10944;
                            uint _11024 = _11018 ? ((_11004 & 1u) | _242) : _242;
                            uint _11026 = _11018 ? ((_11018 ? (_11004 >> 1u) : asuint(_11015)) | _244) : _244;
                            _11044 = _11018 ? ((_249 && (_250 && (_11018 && (3u == _11004)))) ? _10918 : (_11018 ? ((_249 && (_250 && (_11018 && (2u == _11004)))) ? _10914 : _10910) : _10910)) : _10906;
                            _11045 = _11018 ? asuint(float(_11024)) : _246;
                            _11046 = _11018 ? asuint(float(_11026)) : _248;
                            _11047 = _11024;
                            _11048 = _11026;
                        }
                        else
                        {
                            _11044 = _10906;
                            _11045 = _246;
                            _11046 = _248;
                            _11047 = _242;
                            _11048 = _244;
                        }
                        uint _11054 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
                        float _11060 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (min(4u, 2147483584u) >> 2u) * 4 + 0)));
                        float _11064 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (_562 >> 2u) * 4 + 0)));
                        float _11072 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (_208 >> 2u) * 4 + 0)));
                        float _11076 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (_214 >> 2u) * 4 + 0)));
                        float _11080 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (_220 >> 2u) * 4 + 0)));
                        float _11084 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (_226 >> 2u) * 4 + 0)));
                        uint _11093 = min(asuint(asfloat(_39.Load<uint>((min(((_89 >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u);
                        uint _11099 = min((((_89 + 288u) >> 5u) << 2u), 2147483584u);
                        uint _11119 = asuint(heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_335 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_11047, _11048), 0u)).y);
                        float _11121 = 0.5f + asfloat(_11045);
                        float _11123 = 0.5f + asfloat(_11046);
                        bool _11124 = 0u != _10743;
                        uint _11128 = (_249 && (_250 && _11124)) ? 0u : 1065353216u;
                        float _11129 = asfloat(heap_srv_raw(_11054).Load<uint>(shifted(_11054, (_567 >> 2u) * 4 + 0))) + 1.0f;
                        float _11130 = _11072 * 0.5f;
                        float _11132 = (_11072 == 0.0f) ? 0.0f : _11130;
                        float _11138 = asfloat(heap_srv_raw(_11093).Load<uint>(shifted(_11093, (min(272u, 2147483584u) >> 2u) * 4 + 0)));
                        float _11144 = asfloat(heap_srv_raw(_11093).Load<uint>(shifted(_11093, (min(276u, 2147483584u) >> 2u) * 4 + 0)));
                        float _11150 = asfloat(heap_srv_raw(_11093).Load<uint>(shifted(_11093, (min(280u, 2147483584u) >> 2u) * 4 + 0)));
                        float4 _11151 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_11099 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_11047, _11048), 0u));
                        float _11155 = _11076 * 0.5f;
                        float _11157 = (_11076 == 0.0f) ? 0.0f : _11155;
                        float _11159 = _11129 - asfloat(_11044);
                        float _11160 = 1.0f / _11159;
                        float _11161 = _11064 * _11160;
                        bool _11162 = _11064 == 0.0f;
                        float _11165 = (_11162 || (_11160 == 0.0f)) ? 0.0f : _11161;
                        bool _11173 = (_425 | _427) == 0u;
                        float _11178 = (-0.0f) - _11165;
                        float _11179 = (_249 && (_250 && ((1u == (3u & _11119)) || ((2u == (7u & _11119)) || (1u == (1u & (_11119 >> 6u))))))) ? _11178 : _11165;
                        float _11180 = _11151.x + _11121;
                        float _11181 = _11151.y + _11123;
                        float _11182 = _11080 * _11180;
                        bool _11183 = _11080 == 0.0f;
                        float _11186 = (_11183 || (_11180 == 0.0f)) ? 0.0f : _11182;
                        float _11187 = _11084 * _11181;
                        bool _11188 = _11084 == 0.0f;
                        float _11191 = (_11188 || (_11181 == 0.0f)) ? 0.0f : _11187;
                        float _11192 = mad(_11186, 2.0f, -1.0f);
                        bool _11196 = abs(_11192) < 1.0f;
                        bool _11198 = abs(mad(_11191, 2.0f, -1.0f)) < 1.0f;
                        uint _11717;
                        uint _11718;
                        uint _11719;
                        uint _11720;
                        if (_11196 ? (!_11198) : true)
                        {
                            _11717 = _11128;
                            _11718 = _10735;
                            _11719 = 4294967295u;
                            _11720 = _10732;
                        }
                        else
                        {
                            float _11218 = _11123 + _11123;
                            float _11219 = 1.0f + floor(mad(_11076, _11191, -0.5f));
                            float _11220 = 1.0f + floor(mad(_11072, _11186, -0.5f));
                            float _11221 = 1.0f - mad(_11084, _11181, _11191);
                            float _11222 = _11121 + _11121;
                            float _11223 = (-0.0f) - _11218;
                            float _11224 = mad(_11223, _11084, 1.0f);
                            float _11225 = _11084 * _11219;
                            float _11229 = _11080 * _11220;
                            float _11233 = 1.0f / _11157;
                            float _11234 = mad(_11222, _11080, -1.0f);
                            float4 _11241 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 256u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2((_11183 || (_11220 == 0.0f)) ? 0.0f : _11229, (_11188 || (_11219 == 0.0f)) ? 0.0f : _11225));
                            float _11246 = mad(_11157, _11191, -0.25f);
                            float _11248 = mad(_11132, _11186, -0.25f);
                            float _11262 = 1.0f / _11132;
                            float _11263 = mad(asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_589 >> 2u) * 4 + 0))), _11234, mad(_11224, asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_595 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_601 >> 2u) * 4 + 0)))));
                            float _11266 = mad(asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_572 >> 2u) * 4 + 0))), _11234, mad(_11224, asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_577 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_583 >> 2u) * 4 + 0)))));
                            float _11267 = mad(asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_608 >> 2u) * 4 + 0))), _11234, mad(_11224, asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_614 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_10846).Load<uint>(shifted(_10846, (_620 >> 2u) * 4 + 0)))));
                            float _11269 = 1.0f + floor(_11246);
                            float _11270 = 1.0f + floor(_11248);
                            float _11271 = frac(_11246);
                            float _11273 = (_11271 >= 1.0f) ? 0.999999940395355224609375f : _11271;
                            float _11275 = frac(_11248);
                            float _11277 = (_11275 >= 1.0f) ? 0.999999940395355224609375f : _11275;
                            float _11278 = _11269 * _11233;
                            float _11283 = _11270 * _11262;
                            float4 _11290 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 192u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2(((_11270 == 0.0f) || (_11262 == 0.0f)) ? 0.0f : _11283, ((_11269 == 0.0f) || (_11233 == 0.0f)) ? 0.0f : _11278));
                            uint _11292 = asuint(_11290.x);
                            uint _11294 = asuint(_11290.y);
                            uint _11296 = asuint(_11290.z);
                            uint _11298 = asuint(_11290.w);
                            uint _11304 = asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0)));
                            uint4 _11308 = asuint(table_cbv(_11304, 0u));
                            uint4 _11314 = asuint(table_cbv(_11304, 1u));
                            uint4 _11320 = asuint(table_cbv(_11304, 2u));
                            uint4 _11326 = asuint(table_cbv(_11304, 3u));
                            float _11340 = mad(asfloat(_11314.x), _11192, mad(asfloat(_11314.y), _11221, asfloat(_11314.z)));
                            float _11342 = mad(asfloat(_11308.x), _11192, mad(asfloat(_11308.y), _11221, asfloat(_11308.z)));
                            float _11344 = mad(asfloat(_11320.x), _11192, mad(asfloat(_11320.y), _11221, asfloat(_11320.z)));
                            float _11345 = abs(_11241.y);
                            float _11346 = _11340 * _11345;
                            bool _11347 = _11340 == 0.0f;
                            bool _11348 = _11345 == 0.0f;
                            float _11351 = abs(_11241.z);
                            float _11352 = _11340 * _11351;
                            bool _11353 = _11351 == 0.0f;
                            float _11356 = abs(_11241.w);
                            float _11357 = _11340 * _11356;
                            bool _11358 = _11356 == 0.0f;
                            float _11361 = abs(_11241.x);
                            float _11362 = _11340 * _11361;
                            bool _11363 = _11361 == 0.0f;
                            float _11366 = _11342 * _11351;
                            bool _11367 = _11342 == 0.0f;
                            float _11370 = _11342 * _11345;
                            float _11373 = abs(_11179);
                            float _11374 = (-0.0f) - ((_11347 || _11353) ? 0.0f : _11352);
                            float _11376 = (-0.0f) - ((_11347 || _11348) ? 0.0f : _11346);
                            float _11378 = _11344 * _11345;
                            bool _11379 = _11344 == 0.0f;
                            float _11382 = _11344 * _11351;
                            float _11385 = _11342 * _11361;
                            float _11388 = (-0.0f) - ((_11347 || _11363) ? 0.0f : _11362);
                            float _11390 = (-0.0f) - ((_11347 || _11358) ? 0.0f : _11357);
                            float _11392 = _11342 * _11356;
                            float _11395 = asfloat(_11326.y);
                            float _11396 = _11395 + mad(_11263, _11373, _11376);
                            float _11397 = _11395 + mad(_11263, _11373, _11374);
                            float _11398 = (-0.0f) - ((_11367 || _11348) ? 0.0f : _11370);
                            float _11400 = (-0.0f) - ((_11367 || _11353) ? 0.0f : _11366);
                            float _11402 = (-0.0f) - ((_11367 || _11363) ? 0.0f : _11385);
                            float _11404 = (-0.0f) - ((_11379 || _11353) ? 0.0f : _11382);
                            float _11406 = (-0.0f) - ((_11379 || _11348) ? 0.0f : _11378);
                            float _11408 = _11344 * _11356;
                            float _11411 = _11344 * _11361;
                            float _11414 = (-0.0f) - ((_11367 || _11358) ? 0.0f : _11392);
                            float _11416 = asfloat(_11326.x);
                            float _11417 = _11416 + mad(_11266, _11373, _11400);
                            float _11418 = _11397 * _11397;
                            bool _11419 = _11397 == 0.0f;
                            float _11421 = (-0.0f) - _11144;
                            float _11422 = _11421 * _11397;
                            bool _11423 = _11421 == 0.0f;
                            float _11426 = _11416 + mad(_11266, _11373, _11398);
                            float _11427 = _11396 * _11396;
                            bool _11428 = _11396 == 0.0f;
                            float _11430 = _11421 * _11396;
                            float _11433 = _11395 + mad(_11263, _11373, _11390);
                            float _11434 = _11395 + mad(_11263, _11373, _11388);
                            float _11435 = (-0.0f) - ((_11379 || _11363) ? 0.0f : _11411);
                            float _11437 = (-0.0f) - ((_11379 || _11358) ? 0.0f : _11408);
                            float _11439 = asfloat(_11326.z);
                            float _11440 = _11439 + mad(_11267, _11373, _11406);
                            float _11441 = (-0.0f) - _11138;
                            float _11444 = _11434 * _11434;
                            bool _11445 = _11434 == 0.0f;
                            float _11447 = _11416 + mad(_11266, _11373, _11402);
                            float _11448 = _11421 * _11434;
                            float _11451 = _11439 + mad(_11267, _11373, _11404);
                            float _11454 = _11433 * _11433;
                            bool _11455 = _11433 == 0.0f;
                            float _11457 = _11416 + mad(_11266, _11373, _11414);
                            float _11458 = _11421 * _11433;
                            float _11461 = 1.0f / _11076;
                            float _11462 = _11439 + mad(_11267, _11373, _11437);
                            float _11465 = _11439 + mad(_11267, _11373, _11435);
                            float _11469 = (-0.0f) - _11150;
                            float _11470 = mad(_11469, _11451, mad(_11441, _11417, (_11423 || _11419) ? 0.0f : _11422));
                            float _11472 = mad(_11469, _11440, mad(_11441, _11426, (_11423 || _11428) ? 0.0f : _11430));
                            float _11480 = _11373 * _11060;
                            float _11484 = ((_11373 == 0.0f) || (_11060 == 0.0f)) ? 0.0f : _11480;
                            float _11485 = (-0.0f) - _11470;
                            float _11488 = mad(_11469, _11465, mad(_11441, _11447, (_11423 || _11445) ? 0.0f : _11448));
                            float _11489 = (-0.0f) - _11472;
                            float _11492 = mad(_11469, _11462, mad(_11441, _11457, (_11423 || _11455) ? 0.0f : _11458));
                            float _11493 = _11484 * _11461;
                            float _11497 = ((_11484 == 0.0f) || (_11461 == 0.0f)) ? 0.0f : _11493;
                            float _11500 = asfloat(_10940) * asfloat((_249 && (_250 && (_11196 && (_11198 && (0.0f > _11179))))) ? 1090519040u : 1111490560u);
                            float _11501 = (-0.0f) - _11488;
                            float _11504 = (-0.0f) - _11492;
                            uint _11507 = (_11296 >> 8u) & 15u;
                            float _11508 = _11500 * _11497;
                            float _11512 = ((_11500 == 0.0f) || (_11497 == 0.0f)) ? 0.0f : _11508;
                            uint _11514 = (_11294 >> 8u) & 15u;
                            uint _11517 = (_11292 >> 8u) & 15u;
                            uint _11519 = (_11298 >> 8u) & 15u;
                            float _11524 = 1.0f - _11273;
                            float _11525 = _11273 * _11277;
                            bool _11526 = _11273 == 0.0f;
                            bool _11527 = _11277 == 0.0f;
                            float _11529 = (_11526 || _11527) ? 0.0f : _11525;
                            float _11533 = _11524 * _11277;
                            bool _11534 = _11524 == 0.0f;
                            float _11536 = (_11534 || _11527) ? 0.0f : _11533;
                            float _11539 = 1.0f - _11277;
                            float _11553 = _11524 * _11539;
                            bool _11554 = _11539 == 0.0f;
                            float _11556 = (_11534 || _11554) ? 0.0f : _11553;
                            float _11557 = asfloat((_249 && (_250 && (_11196 && (_11198 && ((0u != _11514) && (sqrt(mad(_11489, _11472, mad(_11440, _11440, mad(_11426, _11426, _11428 ? 0.0f : _11427)))) < _11512)))))) ? 1065353216u : 0u);
                            float _11558 = _11529 * _11557;
                            float _11562 = ((_11529 == 0.0f) || (_11557 == 0.0f)) ? 0.0f : _11558;
                            float _11563 = asfloat((_249 && (_250 && (_11196 && (_11198 && ((0u != _11507) && (sqrt(mad(_11485, _11470, mad(_11451, _11451, mad(_11417, _11417, _11419 ? 0.0f : _11418)))) < _11512)))))) ? 1065353216u : 0u);
                            float _11564 = _11536 * _11563;
                            float _11568 = ((_11536 == 0.0f) || (_11563 == 0.0f)) ? 0.0f : _11564;
                            float _11576 = _11539 * _11273;
                            float _11578 = (_11554 || _11526) ? 0.0f : _11576;
                            float _11585 = asfloat((_249 && (_250 && (_11196 && (_11198 && ((0u != _11519) && (sqrt(mad(_11504, _11492, mad(_11462, _11462, mad(_11457, _11457, _11455 ? 0.0f : _11454)))) < _11512)))))) ? 1065353216u : 0u);
                            float _11587 = _11556 * _11585;
                            float _11591 = ((_11556 == 0.0f) || (_11585 == 0.0f)) ? 0.0f : _11587;
                            float _11592 = asfloat((_249 && (_250 && (_11196 && (_11198 && ((0u != _11517) && (sqrt(mad(_11501, _11488, mad(_11465, _11465, mad(_11447, _11447, _11445 ? 0.0f : _11444)))) < _11512)))))) ? 1065353216u : 0u);
                            float _11594 = _11578 * _11592;
                            float _11598 = ((_11578 == 0.0f) || (_11592 == 0.0f)) ? 0.0f : _11594;
                            float _11599 = mad(_11556, _11585, _11568) + mad(_11578, _11592, _11562);
                            uint _15100;
                            uint _15101;
                            uint _15102;
                            uint _15103;
                            if (9.9999997473787516355514526367188e-05f < _11599)
                            {
                                float _11602 = float(_11296 & 255u);
                                float _11603 = 1.0f / _11599;
                                float _11605 = float(_11298 & 255u);
                                float _11607 = float(_11294 & 255u);
                                float _11609 = float(_11507 & 255u);
                                float _11610 = 0.0039215688593685626983642578125f * _11602;
                                float _11613 = (_11602 == 0.0f) ? 0.0f : _11610;
                                float _11615 = float(_11292 & 255u);
                                float _11616 = 0.0039215688593685626983642578125f * _11605;
                                float _11618 = (_11605 == 0.0f) ? 0.0f : _11616;
                                float _11619 = 0.0039215688593685626983642578125f * _11607;
                                float _11621 = (_11607 == 0.0f) ? 0.0f : _11619;
                                float _11624 = _11613 * _11613;
                                float _11626 = (_11613 == 0.0f) ? 0.0f : _11624;
                                float _11627 = _11603 * _11568;
                                bool _11628 = _11603 == 0.0f;
                                float _11631 = (_11628 || (_11568 == 0.0f)) ? 0.0f : _11627;
                                float _11632 = _11618 * _11618;
                                float _11635 = _11603 * _11591;
                                float _11638 = (_11628 || (_11591 == 0.0f)) ? 0.0f : _11635;
                                float _11640 = 0.0039215688593685626983642578125f * _11615;
                                float _11642 = (_11615 == 0.0f) ? 0.0f : _11640;
                                float _11645 = _11609 * _11631;
                                bool _11647 = _11631 == 0.0f;
                                float _11650 = _11626 * _11631;
                                float _11654 = _11621 * _11621;
                                float _11657 = _11603 * _11562;
                                float _11660 = (_11628 || (_11562 == 0.0f)) ? 0.0f : _11657;
                                float _11662 = float(_11517 & 255u);
                                uint _11663 = asuint(_11662);
                                float _11666 = _11642 * _11642;
                                float _11669 = _11603 * _11598;
                                float _11672 = (_11628 || (_11598 == 0.0f)) ? 0.0f : _11669;
                                float _11676 = mad(_11662, _11672, mad(float(_11514 & 255u), _11660, mad(float(_11519 & 255u), _11638, ((_11609 == 0.0f) || _11647) ? 0.0f : _11645)));
                                float _11678 = mad((_11642 == 0.0f) ? 0.0f : _11666, _11672, mad((_11621 == 0.0f) ? 0.0f : _11654, _11660, mad((_11618 == 0.0f) ? 0.0f : _11632, _11638, ((_11626 == 0.0f) || _11647) ? 0.0f : _11650)));
                                bool _11680 = _11124 || _11173;
                                float _11681 = 1.0f + _11676;
                                uint _11683 = _11680 ? asuint(_11681) : _11663;
                                float _11685 = asfloat(_10732) - _11678;
                                uint _11691 = _11683 | _10815;
                                uint _11697 = _11680 ? asuint(((_11691 & 2147483647u) == 0u) ? asfloat(_11691) : min(asfloat(_11683), asfloat(_10815))) : asuint(_11676);
                                float _11709 = 1.0f / asfloat(_11680 ? asuint((((1065353216u | _11697) & 2147483647u) == 0u) ? asfloat(1065353216u & _11697) : max(1.0f, asfloat(_11697))) : _11663);
                                _15100 = _11697;
                                _15101 = asuint(_11638);
                                _15102 = 0u;
                                _15103 = _11680 ? asuint(mad(asfloat(_11680 ? asuint(_11709) : _11663), asfloat(_11680 ? asuint(_11685) : asuint(_11672)), _11678)) : asuint(_11678);
                            }
                            else
                            {
                                _15100 = _11128;
                                _15101 = asuint(_11568);
                                _15102 = 4294967295u;
                                _15103 = _10732;
                            }
                            _11717 = _15100;
                            _11718 = _15101;
                            _11719 = _15102;
                            _11720 = _15103;
                        }
                        bool _11721 = 4294967295u == _11719;
                        float _11722 = asfloat(_10815);
                        bool _11725 = (0.0f < _11722) || (0.0f > _11722);
                        uint _11805;
                        uint _11806;
                        if (_11124 || (_11173 || (_11721 ? (!_11725) : true)))
                        {
                            _11805 = _11717;
                            _11806 = _11720;
                        }
                        else
                        {
                            float _11732 = 1.0f / abs(asfloat(_10900));
                            float _11733 = 1.0f / _950;
                            float _11736 = 1.0f / abs(asfloat(_10947));
                            float _11737 = abs(_11179);
                            float _11738 = (-0.0f) - _11737;
                            float _11742 = 1.0f / abs(asfloat(_10952));
                            float _11745 = abs(mad(_11738, _11732, 1.0f));
                            float _11746 = abs(mad(_11738, _11733, 1.0f));
                            uint _11750 = asuint(_11745) | asuint(_11746);
                            float _11754 = ((_11750 & 2147483647u) == 0u) ? asfloat(_11750) : min(_11745, _11746);
                            float _11758 = abs(mad(_11738, _11736, 1.0f));
                            uint _11761 = asuint(_11758) | asuint(_11754);
                            float _11765 = ((_11761 & 2147483647u) == 0u) ? asfloat(_11761) : min(_11758, _11754);
                            float _11773 = 0.001953125f * _11737;
                            float _11779 = abs(mad(_11738, _11742, 1.0f));
                            uint _11782 = asuint(_11779) | asuint(_11765);
                            _11805 = (_249 && (_250 && (_10966 || (_11721 && (_11725 && ((((_11782 & 2147483647u) == 0u) ? asfloat(_11782) : min(_11779, _11765)) < _10944)))))) ? 1065353216u : asuint(clamp((_11737 == 0.0f) ? 0.0f : _11773, 0.0f, 1.0f));
                            _11806 = (_249 && (_250 && (_11721 && (_11725 && (_11779 < _11765))))) ? _10962 : ((_249 && (_250 && (_11721 && (_11725 && (_11758 < _11754))))) ? _10929 : ((_249 && (_250 && (_11721 && (_11725 && (_11745 < _11746))))) ? _10935 : _10732));
                        }
                        float _11808 = 0.5f + asfloat(_11805);
                        uint _11814 = min((((_89 + 320u) >> 5u) << 2u), 2147483584u);
                        uint _11825 = uint(_11808);
                        uint _11831 = (_249 && (_250 && (0u != _3914))) ? 8192u : 0u;
                        heap_rwtex2d(min(asuint(asfloat(_39.Load<uint>((_11814 >> 2u) * 4 + 0))), 999999u))[uint2(_381, _378)] = asfloat(((((15u < _11825) ? 15u : _11825) << 8u) | _11831) | uint(mad(255.0f, sqrt(asfloat(_11806)), 0.5f))).xxxx;
                        uint _11844 = min(asuint(asfloat(_39.Load<uint>((_305 >> 2u) * 4 + 0))), 999999u);
                        uint _11847 = 2u | _242;
                        uint _11848 = 3u | _242;
                        bool _11849 = _10884 == 0u;
                        uint _11852 = (_249 && (_250 && _11849)) ? 4286578687u : 2139095039u;
                        float4 _11853 = heap_tex2d(_11844).Load(int3(uint2(_11847, _244), 0u));
                        float _11855 = _11853.x;
                        uint _11856 = asuint(_11855);
                        float4 _11857 = heap_tex2d(_11844).Load(int3(uint2(_11848, _244), 0u));
                        float _11859 = _11857.x;
                        uint _11860 = asuint(_11859);
                        float4 _11861 = heap_tex2d(_11844).Load(int3(uint2(_11847, _10837), 0u));
                        float _11863 = _11861.x;
                        uint _11864 = asuint(_11863);
                        float4 _11865 = heap_tex2d(_11844).Load(int3(uint2(_11848, _10837), 0u));
                        float _11867 = _11865.x;
                        uint _11868 = asuint(_11867);
                        uint _11872 = (_249 && (_250 && (0.0f == _11855))) ? _11852 : _11856;
                        uint _11876 = (_249 && (_250 && (0.0f == _11859))) ? _11852 : _11860;
                        float _11877 = asfloat(_11876);
                        float _11878 = asfloat(_11872);
                        bool _11879 = _11877 > _11878;
                        bool _11884 = _11849 ? (!_11879) : true;
                        bool _11886 = _11849 ? false : (_11877 < _11878);
                        uint _11889 = _11884 ? (_11886 ? _11876 : _11872) : _11876;
                        uint _11893 = (_249 && (_250 && (0.0f == _11863))) ? _11852 : _11864;
                        float _11894 = asfloat(_11893);
                        float _11895 = asfloat(_11889);
                        bool _11896 = _11894 > _11895;
                        bool _11900 = _11849 ? false : (_11894 < _11895);
                        uint _11905 = (_11849 ? (!_11896) : true) ? (_11900 ? _11893 : _11889) : _11893;
                        uint _11909 = (_249 && (_250 && (0.0f == _11867))) ? _11852 : _11868;
                        float _11910 = asfloat(_11909);
                        float _11911 = asfloat(_11905);
                        bool _11912 = _11910 > _11911;
                        bool _11916 = _11849 ? false : (_11910 < _11911);
                        uint _11917 = _11916 ? 3u : ((_11849 && _11912) ? 3u : (_11900 ? 2u : ((_11849 && _11896) ? 2u : (_11886 ? 1u : (_11884 ? 0u : ((_11849 && _11879) ? 1u : _11718))))));
                        uint _11953;
                        uint _11954;
                        uint _11955;
                        uint _11956;
                        if (0u != _11917)
                        {
                            float _11925 = 1.0f / abs(asfloat((_11849 ? (!_11912) : true) ? (_11916 ? _11909 : _11905) : _11909));
                            float _11927 = (-0.0f) - abs(_11855);
                            bool _11930 = abs(mad(_11927, _11925, 1.0f)) >= _10944;
                            uint _11938 = _11930 ? ((_11930 ? (_11917 >> 1u) : _248) | _244) : _244;
                            _11953 = _11930 ? asuint(float(_11938)) : _248;
                            _11954 = _11930 ? ((_249 && (_250 && (_11930 && (3u == _11917)))) ? _11868 : (_11930 ? ((_249 && (_250 && (_11930 && (2u == _11917)))) ? _11864 : _11860) : _11856)) : _11856;
                            _11955 = _11930 ? ((_11917 & 1u) | _11847) : _11847;
                            _11956 = _11938;
                        }
                        else
                        {
                            _11953 = _248;
                            _11954 = _11856;
                            _11955 = _11847;
                            _11956 = _244;
                        }
                        uint _11976 = asuint(heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_335 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_11955, _11956), 0u)).y);
                        float _11978 = _11129 - asfloat(_11954);
                        float _11980 = 1.0f / _11978;
                        float _11981 = 0.5f + float(_11955);
                        float _11983 = 0.5f + asfloat(_11953);
                        float4 _11984 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_11099 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_11955, _11956), 0u));
                        float _11995 = _11064 * _11980;
                        float _11998 = (_11162 || (_11980 == 0.0f)) ? 0.0f : _11995;
                        float _12003 = (-0.0f) - _11998;
                        float _12004 = (_249 && (_250 && ((1u == (3u & _11976)) || ((2u == (7u & _11976)) || (1u == (1u & (_11976 >> 6u))))))) ? _12003 : _11998;
                        float _12005 = _11984.x + _11981;
                        float _12006 = _11984.y + _11983;
                        bool _12007 = _427 == 0u;
                        float _12008 = _11080 * _12005;
                        float _12011 = (_11183 || (_12005 == 0.0f)) ? 0.0f : _12008;
                        float _12012 = _11084 * _12006;
                        float _12015 = (_11188 || (_12006 == 0.0f)) ? 0.0f : _12012;
                        float _12016 = mad(_12011, 2.0f, -1.0f);
                        bool _12020 = abs(_12016) < 1.0f;
                        bool _12022 = abs(mad(_12015, 2.0f, -1.0f)) < 1.0f;
                        uint _12576;
                        uint _12577;
                        uint _12578;
                        if (_12020 ? (!_12022) : true)
                        {
                            _12576 = _11128;
                            _12577 = 4294967295u;
                            _12578 = _10732;
                        }
                        else
                        {
                            float _12039 = mad(_11157, _12015, -0.25f);
                            float _12042 = 1.0f + floor(mad(_11072, _12011, -0.5f));
                            float _12043 = 1.0f + floor(mad(_11076, _12015, -0.5f));
                            float _12044 = mad(_11132, _12011, -0.25f);
                            float _12058 = _11080 * _12042;
                            float _12062 = _11084 * _12043;
                            float _12067 = 1.0f / _11132;
                            float _12068 = 1.0f + floor(_12039);
                            float _12069 = _11983 + _11983;
                            uint _12075 = asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0)));
                            uint4 _12079 = asuint(table_cbv(_12075, 0u));
                            uint4 _12085 = asuint(table_cbv(_12075, 1u));
                            uint4 _12091 = asuint(table_cbv(_12075, 2u));
                            uint4 _12097 = asuint(table_cbv(_12075, 3u));
                            float4 _12104 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 256u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2((_11183 || (_12042 == 0.0f)) ? 0.0f : _12058, (_11188 || (_12043 == 0.0f)) ? 0.0f : _12062));
                            float _12109 = 1.0f / _11157;
                            float _12110 = 1.0f + floor(_12044);
                            float _12111 = 1.0f - mad(_11084, _12006, _12015);
                            float _12112 = (-0.0f) - _12069;
                            float _12113 = mad(_12112, _11084, 1.0f);
                            uint _12119 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
                            float _12149 = _12110 * _12067;
                            float _12154 = _11981 + _11981;
                            float _12163 = _12068 * _12109;
                            float _12169 = 1.0f / _11076;
                            float _12170 = mad(_12154, _11080, -1.0f);
                            float _12171 = abs(_12004);
                            float _12172 = _12171 * _11060;
                            float _12176 = ((_12171 == 0.0f) || (_11060 == 0.0f)) ? 0.0f : _12172;
                            float4 _12179 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 192u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2(((_12110 == 0.0f) || (_12067 == 0.0f)) ? 0.0f : _12149, ((_12068 == 0.0f) || (_12109 == 0.0f)) ? 0.0f : _12163));
                            uint _12181 = asuint(_12179.x);
                            uint _12183 = asuint(_12179.y);
                            uint _12185 = asuint(_12179.z);
                            uint _12187 = asuint(_12179.w);
                            float _12193 = frac(_12039);
                            float _12195 = (_12193 >= 1.0f) ? 0.999999940395355224609375f : _12193;
                            float _12205 = frac(_12044);
                            float _12207 = (_12205 >= 1.0f) ? 0.999999940395355224609375f : _12205;
                            float _12209 = mad(asfloat(_12085.x), _12016, mad(asfloat(_12085.y), _12111, asfloat(_12085.z)));
                            float _12213 = mad(asfloat(_12079.x), _12016, mad(asfloat(_12079.y), _12111, asfloat(_12079.z)));
                            float _12215 = mad(asfloat(_12091.x), _12016, mad(asfloat(_12091.y), _12111, asfloat(_12091.z)));
                            float _12217 = _12176 * _12169;
                            float _12221 = ((_12176 == 0.0f) || (_12169 == 0.0f)) ? 0.0f : _12217;
                            float _12224 = asfloat(_10940) * asfloat((_249 && (_250 && (_12020 && (_12022 && (0.0f > _12004))))) ? 1090519040u : 1111490560u);
                            float _12225 = mad(asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_572 >> 2u) * 4 + 0))), _12170, mad(_12113, asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_577 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_583 >> 2u) * 4 + 0)))));
                            float _12226 = _12195 * _12207;
                            bool _12227 = _12195 == 0.0f;
                            bool _12228 = _12207 == 0.0f;
                            float _12230 = (_12227 || _12228) ? 0.0f : _12226;
                            float _12231 = mad(asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_589 >> 2u) * 4 + 0))), _12170, mad(_12113, asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_595 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_601 >> 2u) * 4 + 0)))));
                            float _12232 = mad(asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_608 >> 2u) * 4 + 0))), _12170, mad(_12113, asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_614 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_12119).Load<uint>(shifted(_12119, (_620 >> 2u) * 4 + 0)))));
                            float _12233 = _12224 * _12221;
                            float _12237 = ((_12224 == 0.0f) || (_12221 == 0.0f)) ? 0.0f : _12233;
                            float _12238 = 1.0f - _12195;
                            float _12239 = 1.0f - _12207;
                            float _12240 = _12238 * _12207;
                            bool _12241 = _12238 == 0.0f;
                            float _12243 = (_12241 || _12228) ? 0.0f : _12240;
                            float _12244 = _12238 * _12239;
                            bool _12245 = _12239 == 0.0f;
                            float _12247 = (_12241 || _12245) ? 0.0f : _12244;
                            float _12248 = _12239 * _12195;
                            float _12250 = (_12245 || _12227) ? 0.0f : _12248;
                            float _12251 = abs(_12104.z);
                            float _12252 = _12209 * _12251;
                            bool _12253 = _12209 == 0.0f;
                            bool _12254 = _12251 == 0.0f;
                            float _12257 = abs(_12104.y);
                            float _12258 = _12209 * _12257;
                            bool _12259 = _12257 == 0.0f;
                            float _12262 = abs(_12104.w);
                            float _12263 = _12213 * _12262;
                            bool _12264 = _12213 == 0.0f;
                            bool _12265 = _12262 == 0.0f;
                            float _12268 = _12209 * _12262;
                            float _12271 = _12215 * _12262;
                            bool _12272 = _12215 == 0.0f;
                            float _12275 = _12213 * _12251;
                            float _12278 = (-0.0f) - ((_12253 || _12254) ? 0.0f : _12252);
                            float _12280 = abs(_12104.x);
                            float _12281 = _12209 * _12280;
                            bool _12282 = _12280 == 0.0f;
                            float _12285 = _12213 * _12280;
                            float _12288 = _12213 * _12257;
                            float _12291 = (-0.0f) - ((_12253 || _12259) ? 0.0f : _12258);
                            float _12293 = (-0.0f) - ((_12253 || _12265) ? 0.0f : _12268);
                            float _12295 = _12215 * _12251;
                            float _12298 = (-0.0f) - ((_12264 || _12254) ? 0.0f : _12275);
                            float _12300 = asfloat(_12097.y);
                            float _12301 = _12300 + mad(_12231, _12171, _12278);
                            float _12302 = (-0.0f) - ((_12253 || _12282) ? 0.0f : _12281);
                            float _12304 = _12215 * _12257;
                            float _12307 = (-0.0f) - ((_12264 || _12259) ? 0.0f : _12288);
                            float _12309 = _12300 + mad(_12231, _12171, _12291);
                            float _12310 = (-0.0f) - ((_12272 || _12254) ? 0.0f : _12295);
                            float _12312 = (-0.0f) - ((_12264 || _12265) ? 0.0f : _12263);
                            float _12314 = _12300 + mad(_12231, _12171, _12293);
                            float _12315 = (-0.0f) - _11144;
                            float _12316 = _12315 * _12301;
                            bool _12317 = _12315 == 0.0f;
                            bool _12318 = _12301 == 0.0f;
                            float _12321 = asfloat(_12097.x);
                            float _12322 = _12321 + mad(_12225, _12171, _12298);
                            float _12323 = _12301 * _12301;
                            float _12325 = _12215 * _12280;
                            float _12328 = (-0.0f) - ((_12272 || _12259) ? 0.0f : _12304);
                            float _12330 = (-0.0f) - ((_12264 || _12282) ? 0.0f : _12285);
                            float _12332 = _12315 * _12309;
                            bool _12333 = _12309 == 0.0f;
                            float _12336 = _12321 + mad(_12225, _12171, _12307);
                            float _12337 = _12309 * _12309;
                            float _12339 = _12300 + mad(_12231, _12171, _12302);
                            float _12340 = (-0.0f) - ((_12272 || _12265) ? 0.0f : _12271);
                            float _12342 = _12321 + mad(_12225, _12171, _12312);
                            float _12343 = _12315 * _12314;
                            bool _12344 = _12314 == 0.0f;
                            float _12347 = _12314 * _12314;
                            float _12349 = asfloat(_12097.z);
                            float _12350 = _12349 + mad(_12232, _12171, _12310);
                            float _12351 = (-0.0f) - _11138;
                            float _12354 = (-0.0f) - ((_12272 || _12282) ? 0.0f : _12325);
                            float _12356 = _12321 + mad(_12225, _12171, _12330);
                            float _12357 = _12315 * _12339;
                            bool _12358 = _12339 == 0.0f;
                            float _12361 = _12339 * _12339;
                            float _12363 = _12349 + mad(_12232, _12171, _12328);
                            float _12366 = _12349 + mad(_12232, _12171, _12340);
                            float _12369 = (-0.0f) - _11150;
                            float _12370 = mad(_12369, _12350, mad(_12351, _12322, (_12317 || _12318) ? 0.0f : _12316));
                            float _12372 = _12349 + mad(_12232, _12171, _12354);
                            float _12375 = mad(_12369, _12363, mad(_12351, _12336, (_12317 || _12333) ? 0.0f : _12332));
                            float _12377 = mad(_12369, _12366, mad(_12351, _12342, (_12317 || _12344) ? 0.0f : _12343));
                            float _12379 = (-0.0f) - _12370;
                            float _12381 = mad(_12369, _12372, mad(_12351, _12356, (_12317 || _12358) ? 0.0f : _12357));
                            float _12383 = (-0.0f) - _12375;
                            float _12385 = (-0.0f) - _12377;
                            uint _12389 = (_12185 >> 8u) & 15u;
                            float _12390 = (-0.0f) - _12381;
                            uint _12393 = (_12183 >> 8u) & 15u;
                            uint _12395 = (_12187 >> 8u) & 15u;
                            uint _12399 = (_12181 >> 8u) & 15u;
                            float _12421 = asfloat((_249 && (_250 && (_12020 && (_12022 && ((0u != _12389) && (sqrt(mad(_12379, _12370, mad(_12350, _12350, mad(_12322, _12322, _12318 ? 0.0f : _12323)))) < _12237)))))) ? 1065353216u : 0u);
                            float _12422 = _12243 * _12421;
                            float _12426 = ((_12243 == 0.0f) || (_12421 == 0.0f)) ? 0.0f : _12422;
                            float _12433 = asfloat((_249 && (_250 && (_12020 && (_12022 && ((0u != _12393) && (sqrt(mad(_12383, _12375, mad(_12363, _12363, mad(_12336, _12336, _12333 ? 0.0f : _12337)))) < _12237)))))) ? 1065353216u : 0u);
                            float _12434 = _12230 * _12433;
                            float _12438 = ((_12230 == 0.0f) || (_12433 == 0.0f)) ? 0.0f : _12434;
                            float _12445 = asfloat((_249 && (_250 && (_12020 && (_12022 && ((0u != _12395) && (sqrt(mad(_12385, _12377, mad(_12366, _12366, mad(_12342, _12342, _12344 ? 0.0f : _12347)))) < _12237)))))) ? 1065353216u : 0u);
                            float _12447 = _12247 * _12445;
                            float _12451 = ((_12247 == 0.0f) || (_12445 == 0.0f)) ? 0.0f : _12447;
                            float _12452 = asfloat((_249 && (_250 && (_12020 && (_12022 && ((0u != _12399) && (sqrt(mad(_12390, _12381, mad(_12372, _12372, mad(_12356, _12356, _12358 ? 0.0f : _12361)))) < _12237)))))) ? 1065353216u : 0u);
                            float _12454 = _12250 * _12452;
                            float _12458 = ((_12250 == 0.0f) || (_12452 == 0.0f)) ? 0.0f : _12454;
                            float _12459 = mad(_12247, _12445, _12426) + mad(_12250, _12452, _12438);
                            uint _15097;
                            uint _15098;
                            uint _15099;
                            if (9.9999997473787516355514526367188e-05f < _12459)
                            {
                                float _12462 = float(_12185 & 255u);
                                float _12463 = 1.0f / _12459;
                                float _12465 = float(_12187 & 255u);
                                float _12467 = float(_12183 & 255u);
                                float _12470 = 0.0039215688593685626983642578125f * _12462;
                                float _12472 = (_12462 == 0.0f) ? 0.0f : _12470;
                                float _12474 = float(_12389 & 255u);
                                float _12475 = 0.0039215688593685626983642578125f * _12465;
                                float _12477 = (_12465 == 0.0f) ? 0.0f : _12475;
                                float _12479 = float(_12181 & 255u);
                                float _12480 = 0.0039215688593685626983642578125f * _12467;
                                float _12482 = (_12467 == 0.0f) ? 0.0f : _12480;
                                float _12483 = _12472 * _12472;
                                float _12485 = (_12472 == 0.0f) ? 0.0f : _12483;
                                float _12486 = _12463 * _12426;
                                bool _12487 = _12463 == 0.0f;
                                float _12490 = (_12487 || (_12426 == 0.0f)) ? 0.0f : _12486;
                                float _12491 = _12477 * _12477;
                                float _12494 = _12463 * _12451;
                                float _12497 = (_12487 || (_12451 == 0.0f)) ? 0.0f : _12494;
                                float _12498 = 0.0039215688593685626983642578125f * _12479;
                                float _12500 = (_12479 == 0.0f) ? 0.0f : _12498;
                                float _12503 = _12474 * _12490;
                                bool _12505 = _12490 == 0.0f;
                                float _12508 = _12485 * _12490;
                                float _12512 = _12482 * _12482;
                                float _12514 = (_12482 == 0.0f) ? 0.0f : _12512;
                                float _12516 = _12463 * _12438;
                                float _12519 = (_12487 || (_12438 == 0.0f)) ? 0.0f : _12516;
                                float _12524 = _12500 * _12500;
                                float _12526 = (_12500 == 0.0f) ? 0.0f : _12524;
                                uint _12527 = asuint(_12526);
                                float _12528 = _12463 * _12458;
                                float _12531 = (_12487 || (_12458 == 0.0f)) ? 0.0f : _12528;
                                float _12535 = mad(float(_12399 & 255u), _12531, mad(float(_12393 & 255u), _12519, mad(float(_12395 & 255u), _12497, ((_12474 == 0.0f) || _12505) ? 0.0f : _12503)));
                                float _12537 = mad(_12526, _12531, mad(_12514, _12519, mad((_12477 == 0.0f) ? 0.0f : _12491, _12497, ((_12485 == 0.0f) || _12505) ? 0.0f : _12508)));
                                bool _12540 = _11124 || (_426 && _12007);
                                float _12541 = 1.0f + _12535;
                                uint _12543 = _12540 ? asuint(_12541) : asuint(_12531);
                                float _12545 = asfloat(_10732) - _12537;
                                uint _12550 = _12543 | _10815;
                                uint _12556 = _12540 ? asuint(((_12550 & 2147483647u) == 0u) ? asfloat(_12550) : min(asfloat(_12543), _11722)) : asuint(_12535);
                                float _12568 = 1.0f / asfloat(_12540 ? asuint((((1065353216u | _12556) & 2147483647u) == 0u) ? asfloat(1065353216u & _12556) : max(1.0f, asfloat(_12556))) : _12527);
                                _15097 = _12556;
                                _15098 = 0u;
                                _15099 = _12540 ? asuint(mad(asfloat(_12540 ? asuint(_12568) : _12527), asfloat(_12540 ? asuint(_12545) : asuint(_12514)), _12537)) : asuint(_12537);
                            }
                            else
                            {
                                _15097 = _11128;
                                _15098 = 4294967295u;
                                _15099 = _10732;
                            }
                            _12576 = _15097;
                            _12577 = _15098;
                            _12578 = _15099;
                        }
                        bool _12579 = 4294967295u == _12577;
                        bool _12580 = !_12579;
                        uint _12667;
                        uint _12668;
                        if (_11124 || (_11725 ? (_426 ? (_12007 || _12580) : _12580) : true))
                        {
                            _12667 = _12576;
                            _12668 = _12578;
                        }
                        else
                        {
                            float _12585 = 1.0f / _950;
                            float _12588 = 1.0f / abs(asfloat(_10900));
                            float _12591 = 1.0f / abs(asfloat(_10947));
                            float _12592 = abs(_12004);
                            float _12593 = (-0.0f) - _12592;
                            float _12597 = 1.0f / abs(asfloat(_10952));
                            float _12600 = abs(mad(_12593, _12588, 1.0f));
                            float _12601 = abs(mad(_12593, _12585, 1.0f));
                            uint _12605 = asuint(_12600) | asuint(_12601);
                            float _12609 = ((_12605 & 2147483647u) == 0u) ? asfloat(_12605) : min(_12600, _12601);
                            float _12613 = abs(mad(_12593, _12591, 1.0f));
                            uint _12616 = asuint(_12613) | asuint(_12609);
                            float _12620 = ((_12616 & 2147483647u) == 0u) ? asfloat(_12616) : min(_12613, _12609);
                            bool _12622 = _12579 && (_12600 < _12601);
                            float _12630 = 0.001953125f * _12592;
                            float _12635 = abs(mad(_12593, _12597, 1.0f));
                            uint _12638 = asuint(_12635) | asuint(_12620);
                            bool _12644 = _12579 && (_12613 < _12609);
                            bool _12652 = _12579 && (_12635 < _12620);
                            bool _12659 = _12579 && ((((_12638 & 2147483647u) == 0u) ? asfloat(_12638) : min(_12635, _12620)) < _10944);
                            _12667 = (_249 && (_250 && (_10966 || (_11725 && (_426 ? (_12007 ? false : _12659) : _12659))))) ? 1065353216u : asuint(clamp((_12592 == 0.0f) ? 0.0f : _12630, 0.0f, 1.0f));
                            _12668 = (_249 && (_250 && (_11725 && (_426 ? (_12007 ? false : _12652) : _12652)))) ? _10962 : ((_249 && (_250 && (_11725 && (_426 ? (_12007 ? false : _12644) : _12644)))) ? _10929 : ((_249 && (_250 && (_11725 && (_426 ? (_12007 ? false : _12622) : _12622)))) ? _10935 : _10732));
                        }
                        float _12672 = 0.5f + asfloat(_12667);
                        uint _12681 = uint(_12672);
                        uint _12688 = ((((15u < _12681) ? 15u : _12681) << 8u) | _11831) | uint(mad(255.0f, sqrt(asfloat(_12668)), 0.5f));
                        uint _12689 = 1u | _381;
                        heap_rwtex2d(min(asuint(asfloat(_39.Load<uint>((_11814 >> 2u) * 4 + 0))), 999999u))[uint2(_12689, _378)] = asfloat(_12688).xxxx;
                        uint _12698 = min(asuint(asfloat(_39.Load<uint>((_305 >> 2u) * 4 + 0))), 999999u);
                        uint _12701 = 2u | _244;
                        uint _12702 = 3u | _244;
                        float4 _12703 = heap_tex2d(_12698).Load(int3(uint2(_242, _12701), 0u));
                        float _12705 = _12703.x;
                        uint _12706 = asuint(_12705);
                        float4 _12707 = heap_tex2d(_12698).Load(int3(uint2(_10836, _12701), 0u));
                        float _12709 = _12707.x;
                        uint _12710 = asuint(_12709);
                        float4 _12711 = heap_tex2d(_12698).Load(int3(uint2(_242, _12702), 0u));
                        float _12713 = _12711.x;
                        uint _12714 = asuint(_12713);
                        float4 _12715 = heap_tex2d(_12698).Load(int3(uint2(_10836, _12702), 0u));
                        float _12717 = _12715.x;
                        uint _12718 = asuint(_12717);
                        uint _12722 = (_249 && (_250 && (0.0f == _12705))) ? _11852 : _12706;
                        uint _12726 = (_249 && (_250 && (0.0f == _12709))) ? _11852 : _12710;
                        float _12727 = asfloat(_12726);
                        float _12728 = asfloat(_12722);
                        bool _12729 = _12727 > _12728;
                        bool _12734 = _11849 ? (!_12729) : true;
                        bool _12736 = _11849 ? false : (_12727 < _12728);
                        uint _12739 = _12734 ? (_12736 ? _12726 : _12722) : _12726;
                        uint _12743 = (_249 && (_250 && (0.0f == _12713))) ? _11852 : _12714;
                        float _12744 = asfloat(_12743);
                        float _12745 = asfloat(_12739);
                        bool _12746 = _12744 > _12745;
                        bool _12750 = _11849 ? false : (_12744 < _12745);
                        uint _12755 = (_11849 ? (!_12746) : true) ? (_12750 ? _12743 : _12739) : _12743;
                        uint _12759 = (_249 && (_250 && (0.0f == _12717))) ? _11852 : _12718;
                        float _12760 = asfloat(_12759);
                        float _12761 = asfloat(_12755);
                        bool _12762 = _12760 > _12761;
                        bool _12766 = _11849 ? false : (_12760 < _12761);
                        uint _12767 = _12766 ? 3u : ((_11849 && _12762) ? 3u : (_12750 ? 2u : ((_11849 && _12746) ? 2u : (_12736 ? 1u : (_12734 ? 0u : ((_11849 && _12729) ? 1u : _12688))))));
                        uint _12804;
                        uint _12805;
                        uint _12806;
                        uint _12807;
                        if (0u != _12767)
                        {
                            float _12775 = 1.0f / abs(asfloat((_11849 ? (!_12762) : true) ? (_12766 ? _12759 : _12755) : _12759));
                            float _12777 = (-0.0f) - abs(_12705);
                            float _12778 = mad(_12777, _12775, 1.0f);
                            bool _12781 = abs(_12778) >= _10944;
                            uint _12787 = _12781 ? ((_12767 & 1u) | _242) : _242;
                            _12804 = _12787;
                            _12805 = _12781 ? asuint(float(_12787)) : _246;
                            _12806 = _12781 ? ((_249 && (_250 && (_12781 && (3u == _12767)))) ? _12718 : (_12781 ? ((_249 && (_250 && (_12781 && (2u == _12767)))) ? _12714 : _12710) : asuint(_12778))) : _12706;
                            _12807 = _12781 ? ((_12781 ? (_12767 >> 1u) : _246) | _12701) : _12701;
                        }
                        else
                        {
                            _12804 = _242;
                            _12805 = _246;
                            _12806 = _12706;
                            _12807 = _12701;
                        }
                        uint _12827 = asuint(heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_335 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_12804, _12807), 0u)).y);
                        float _12829 = 0.5f + asfloat(_12805);
                        float4 _12830 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_11099 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_12804, _12807), 0u));
                        float _12835 = _11129 - asfloat(_12806);
                        float _12837 = 1.0f / _12835;
                        float _12838 = 0.5f + float(_12807);
                        float _12839 = _11064 * _12837;
                        float _12842 = (_11162 || (_12837 == 0.0f)) ? 0.0f : _12839;
                        bool _12850 = _425 == 0u;
                        float _12855 = (-0.0f) - _12842;
                        float _12856 = (_249 && (_250 && ((1u == (3u & _12827)) || ((2u == (7u & _12827)) || (1u == (1u & (_12827 >> 6u))))))) ? _12855 : _12842;
                        float _12857 = _12830.x + _12829;
                        float _12858 = _12830.y + _12838;
                        float _12859 = _11080 * _12857;
                        float _12862 = (_11183 || (_12857 == 0.0f)) ? 0.0f : _12859;
                        float _12863 = _11084 * _12858;
                        float _12866 = (_11188 || (_12858 == 0.0f)) ? 0.0f : _12863;
                        float _12867 = mad(_12862, 2.0f, -1.0f);
                        bool _12871 = abs(_12867) < 1.0f;
                        bool _12873 = abs(mad(_12866, 2.0f, -1.0f)) < 1.0f;
                        uint _13426;
                        uint _13427;
                        uint _13428;
                        if (_12871 ? (!_12873) : true)
                        {
                            _13426 = _11128;
                            _13427 = 4294967295u;
                            _13428 = _10732;
                        }
                        else
                        {
                            float _12890 = mad(_11132, _12862, -0.25f);
                            float _12893 = 1.0f + floor(mad(_11072, _12862, -0.5f));
                            float _12894 = 1.0f + floor(mad(_11076, _12866, -0.5f));
                            float _12895 = mad(_11157, _12866, -0.25f);
                            float _12909 = _11080 * _12893;
                            float _12913 = _11084 * _12894;
                            float _12918 = 1.0f / _11132;
                            float _12919 = 1.0f + floor(_12890);
                            float _12920 = 1.0f - mad(_11084, _12858, _12866);
                            float _12921 = _12838 + _12838;
                            float4 _12925 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 256u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2((_11183 || (_12893 == 0.0f)) ? 0.0f : _12909, (_11188 || (_12894 == 0.0f)) ? 0.0f : _12913));
                            float _12930 = 1.0f / _11157;
                            float _12931 = 1.0f + floor(_12895);
                            uint _12937 = asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0)));
                            uint4 _12941 = asuint(table_cbv(_12937, 0u));
                            uint4 _12947 = asuint(table_cbv(_12937, 1u));
                            uint4 _12953 = asuint(table_cbv(_12937, 2u));
                            uint4 _12959 = asuint(table_cbv(_12937, 3u));
                            float _12963 = (-0.0f) - _12921;
                            float _12964 = mad(_12963, _11084, 1.0f);
                            uint _12970 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
                            float _12988 = _12919 * _12918;
                            float _13013 = 1.0f / _11076;
                            float _13014 = _12931 * _12930;
                            float _13019 = _12829 + _12829;
                            float _13021 = abs(_12856);
                            float _13022 = _13021 * _11060;
                            float _13026 = ((_13021 == 0.0f) || (_11060 == 0.0f)) ? 0.0f : _13022;
                            float _13027 = frac(_12895);
                            float _13029 = (_13027 >= 1.0f) ? 0.999999940395355224609375f : _13027;
                            float4 _13032 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 192u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2(((_12919 == 0.0f) || (_12918 == 0.0f)) ? 0.0f : _12988, ((_12931 == 0.0f) || (_12930 == 0.0f)) ? 0.0f : _13014));
                            uint _13034 = asuint(_13032.x);
                            uint _13036 = asuint(_13032.y);
                            uint _13038 = asuint(_13032.z);
                            uint _13040 = asuint(_13032.w);
                            float _13041 = mad(_13019, _11080, -1.0f);
                            float _13047 = _13026 * _13013;
                            float _13051 = ((_13026 == 0.0f) || (_13013 == 0.0f)) ? 0.0f : _13047;
                            float _13052 = frac(_12890);
                            float _13054 = (_13052 >= 1.0f) ? 0.999999940395355224609375f : _13052;
                            float _13060 = asfloat(_10940) * asfloat((_249 && (_250 && (_12871 && (_12873 && (0.0f > _12856))))) ? 1090519040u : 1111490560u);
                            float _13070 = _13060 * _13051;
                            float _13074 = ((_13060 == 0.0f) || (_13051 == 0.0f)) ? 0.0f : _13070;
                            float _13076 = mad(asfloat(_12947.x), _12867, mad(asfloat(_12947.y), _12920, asfloat(_12947.z)));
                            float _13077 = 1.0f - _13054;
                            float _13078 = 1.0f - _13029;
                            float _13080 = mad(asfloat(_12941.x), _12867, mad(asfloat(_12941.y), _12920, asfloat(_12941.z)));
                            float _13082 = mad(asfloat(_12953.x), _12867, mad(asfloat(_12953.y), _12920, asfloat(_12953.z)));
                            float _13083 = mad(asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_589 >> 2u) * 4 + 0))), _13041, mad(_12964, asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_595 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_601 >> 2u) * 4 + 0)))));
                            float _13084 = mad(asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_572 >> 2u) * 4 + 0))), _13041, mad(_12964, asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_577 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_583 >> 2u) * 4 + 0)))));
                            float _13085 = mad(asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_608 >> 2u) * 4 + 0))), _13041, mad(_12964, asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_614 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_12970).Load<uint>(shifted(_12970, (_620 >> 2u) * 4 + 0)))));
                            float _13086 = _13078 * _13054;
                            bool _13087 = _13078 == 0.0f;
                            bool _13088 = _13054 == 0.0f;
                            float _13090 = (_13087 || _13088) ? 0.0f : _13086;
                            float _13091 = _13078 * _13077;
                            bool _13092 = _13077 == 0.0f;
                            float _13094 = (_13087 || _13092) ? 0.0f : _13091;
                            float _13095 = _13029 * _13054;
                            bool _13096 = _13029 == 0.0f;
                            float _13098 = (_13096 || _13088) ? 0.0f : _13095;
                            float _13099 = _13077 * _13029;
                            float _13101 = (_13092 || _13096) ? 0.0f : _13099;
                            float _13102 = abs(_12925.z);
                            float _13103 = _13076 * _13102;
                            bool _13104 = _13076 == 0.0f;
                            bool _13105 = _13102 == 0.0f;
                            float _13108 = abs(_12925.y);
                            float _13109 = _13076 * _13108;
                            bool _13110 = _13108 == 0.0f;
                            float _13113 = abs(_12925.w);
                            float _13114 = _13080 * _13113;
                            bool _13115 = _13080 == 0.0f;
                            bool _13116 = _13113 == 0.0f;
                            float _13119 = _13076 * _13113;
                            float _13122 = _13082 * _13113;
                            bool _13123 = _13082 == 0.0f;
                            float _13126 = _13080 * _13102;
                            float _13129 = (-0.0f) - ((_13104 || _13105) ? 0.0f : _13103);
                            float _13131 = abs(_12925.x);
                            float _13132 = _13076 * _13131;
                            bool _13133 = _13131 == 0.0f;
                            float _13136 = _13080 * _13131;
                            float _13139 = _13080 * _13108;
                            float _13142 = (-0.0f) - ((_13104 || _13110) ? 0.0f : _13109);
                            float _13144 = (-0.0f) - ((_13104 || _13116) ? 0.0f : _13119);
                            float _13146 = _13082 * _13102;
                            float _13149 = (-0.0f) - ((_13115 || _13105) ? 0.0f : _13126);
                            float _13151 = asfloat(_12959.y);
                            float _13152 = _13151 + mad(_13083, _13021, _13129);
                            float _13153 = (-0.0f) - ((_13104 || _13133) ? 0.0f : _13132);
                            float _13155 = _13082 * _13108;
                            float _13158 = (-0.0f) - ((_13115 || _13110) ? 0.0f : _13139);
                            float _13160 = _13151 + mad(_13083, _13021, _13142);
                            float _13161 = (-0.0f) - ((_13123 || _13105) ? 0.0f : _13146);
                            float _13163 = (-0.0f) - ((_13115 || _13116) ? 0.0f : _13114);
                            float _13165 = _13151 + mad(_13083, _13021, _13144);
                            float _13166 = (-0.0f) - _11144;
                            float _13167 = _13166 * _13152;
                            bool _13168 = _13166 == 0.0f;
                            bool _13169 = _13152 == 0.0f;
                            float _13172 = asfloat(_12959.x);
                            float _13173 = _13172 + mad(_13084, _13021, _13149);
                            float _13174 = _13152 * _13152;
                            float _13176 = _13082 * _13131;
                            float _13179 = (-0.0f) - ((_13115 || _13133) ? 0.0f : _13136);
                            float _13181 = _13166 * _13160;
                            bool _13182 = _13160 == 0.0f;
                            float _13185 = _13172 + mad(_13084, _13021, _13158);
                            float _13186 = _13160 * _13160;
                            float _13188 = _13151 + mad(_13083, _13021, _13153);
                            float _13189 = (-0.0f) - ((_13123 || _13110) ? 0.0f : _13155);
                            float _13191 = (-0.0f) - ((_13123 || _13116) ? 0.0f : _13122);
                            float _13193 = _13172 + mad(_13084, _13021, _13163);
                            float _13194 = _13166 * _13165;
                            bool _13195 = _13165 == 0.0f;
                            float _13198 = _13165 * _13165;
                            float _13200 = asfloat(_12959.z);
                            float _13201 = _13200 + mad(_13085, _13021, _13161);
                            float _13202 = (-0.0f) - _11138;
                            float _13205 = (-0.0f) - ((_13123 || _13133) ? 0.0f : _13176);
                            float _13207 = _13172 + mad(_13084, _13021, _13179);
                            float _13208 = _13166 * _13188;
                            bool _13209 = _13188 == 0.0f;
                            float _13212 = _13188 * _13188;
                            float _13214 = _13200 + mad(_13085, _13021, _13189);
                            float _13217 = _13200 + mad(_13085, _13021, _13191);
                            float _13220 = (-0.0f) - _11150;
                            float _13221 = mad(_13220, _13201, mad(_13202, _13173, (_13168 || _13169) ? 0.0f : _13167));
                            float _13223 = _13200 + mad(_13085, _13021, _13205);
                            float _13226 = mad(_13220, _13214, mad(_13202, _13185, (_13168 || _13182) ? 0.0f : _13181));
                            float _13228 = mad(_13220, _13217, mad(_13202, _13193, (_13168 || _13195) ? 0.0f : _13194));
                            float _13230 = (-0.0f) - _13221;
                            float _13232 = mad(_13220, _13223, mad(_13202, _13207, (_13168 || _13209) ? 0.0f : _13208));
                            float _13234 = (-0.0f) - _13226;
                            float _13236 = (-0.0f) - _13228;
                            uint _13240 = (_13038 >> 8u) & 15u;
                            float _13241 = (-0.0f) - _13232;
                            uint _13244 = (_13036 >> 8u) & 15u;
                            uint _13246 = (_13040 >> 8u) & 15u;
                            uint _13250 = (_13034 >> 8u) & 15u;
                            float _13271 = asfloat((_249 && (_250 && (_12871 && (_12873 && ((0u != _13240) && (sqrt(mad(_13230, _13221, mad(_13201, _13201, mad(_13173, _13173, _13169 ? 0.0f : _13174)))) < _13074)))))) ? 1065353216u : 0u);
                            float _13272 = _13090 * _13271;
                            float _13276 = ((_13090 == 0.0f) || (_13271 == 0.0f)) ? 0.0f : _13272;
                            float _13284 = asfloat((_249 && (_250 && (_12871 && (_12873 && ((0u != _13244) && (sqrt(mad(_13234, _13226, mad(_13214, _13214, mad(_13185, _13185, _13182 ? 0.0f : _13186)))) < _13074)))))) ? 1065353216u : 0u);
                            float _13285 = _13098 * _13284;
                            float _13289 = ((_13098 == 0.0f) || (_13284 == 0.0f)) ? 0.0f : _13285;
                            float _13296 = asfloat((_249 && (_250 && (_12871 && (_12873 && ((0u != _13246) && (sqrt(mad(_13236, _13228, mad(_13217, _13217, mad(_13193, _13193, _13195 ? 0.0f : _13198)))) < _13074)))))) ? 1065353216u : 0u);
                            float _13298 = _13094 * _13296;
                            float _13302 = ((_13094 == 0.0f) || (_13296 == 0.0f)) ? 0.0f : _13298;
                            float _13303 = asfloat((_249 && (_250 && (_12871 && (_12873 && ((0u != _13250) && (sqrt(mad(_13241, _13232, mad(_13223, _13223, mad(_13207, _13207, _13209 ? 0.0f : _13212)))) < _13074)))))) ? 1065353216u : 0u);
                            float _13305 = _13101 * _13303;
                            float _13309 = ((_13101 == 0.0f) || (_13303 == 0.0f)) ? 0.0f : _13305;
                            float _13310 = mad(_13094, _13296, _13276) + mad(_13101, _13303, _13289);
                            uint _15094;
                            uint _15095;
                            uint _15096;
                            if (9.9999997473787516355514526367188e-05f < _13310)
                            {
                                float _13312 = 1.0f / _13310;
                                uint _13313 = asuint(_13312);
                                float _13315 = float(_13038 & 255u);
                                float _13317 = float(_13040 & 255u);
                                float _13319 = float(_13036 & 255u);
                                float _13323 = float(_13240 & 255u);
                                float _13324 = 0.0039215688593685626983642578125f * _13315;
                                float _13326 = (_13315 == 0.0f) ? 0.0f : _13324;
                                float _13327 = 0.0039215688593685626983642578125f * _13317;
                                float _13329 = (_13317 == 0.0f) ? 0.0f : _13327;
                                float _13331 = float(_13034 & 255u);
                                float _13332 = 0.0039215688593685626983642578125f * _13319;
                                float _13334 = (_13319 == 0.0f) ? 0.0f : _13332;
                                float _13335 = _13312 * _13276;
                                bool _13336 = _13312 == 0.0f;
                                float _13339 = (_13336 || (_13276 == 0.0f)) ? 0.0f : _13335;
                                float _13340 = _13326 * _13326;
                                float _13342 = (_13326 == 0.0f) ? 0.0f : _13340;
                                float _13343 = _13329 * _13329;
                                float _13346 = _13312 * _13302;
                                float _13349 = (_13336 || (_13302 == 0.0f)) ? 0.0f : _13346;
                                float _13350 = 0.0039215688593685626983642578125f * _13331;
                                float _13352 = (_13331 == 0.0f) ? 0.0f : _13350;
                                float _13353 = _13323 * _13339;
                                bool _13355 = _13339 == 0.0f;
                                float _13358 = _13342 * _13339;
                                float _13364 = _13334 * _13334;
                                float _13367 = _13312 * _13289;
                                float _13370 = (_13336 || (_13289 == 0.0f)) ? 0.0f : _13367;
                                float _13375 = _13352 * _13352;
                                float _13377 = (_13352 == 0.0f) ? 0.0f : _13375;
                                float _13379 = _13312 * _13309;
                                float _13382 = (_13336 || (_13309 == 0.0f)) ? 0.0f : _13379;
                                float _13385 = mad(float(_13250 & 255u), _13382, mad(float(_13244 & 255u), _13370, mad(float(_13246 & 255u), _13349, ((_13323 == 0.0f) || _13355) ? 0.0f : _13353)));
                                uint _13386 = asuint(_13385);
                                float _13387 = mad(_13377, _13382, mad((_13334 == 0.0f) ? 0.0f : _13364, _13370, mad((_13329 == 0.0f) ? 0.0f : _13343, _13349, ((_13342 == 0.0f) || _13355) ? 0.0f : _13358)));
                                bool _13390 = _11124 || (_12850 && _428);
                                float _13391 = 1.0f + _13385;
                                uint _13393 = _13390 ? asuint(_13391) : _13386;
                                float _13395 = asfloat(_10732) - _13387;
                                uint _13400 = _13393 | _10815;
                                uint _13406 = _13390 ? asuint(((_13400 & 2147483647u) == 0u) ? asfloat(_13400) : min(asfloat(_13393), _11722)) : _13386;
                                float _13418 = 1.0f / asfloat(_13390 ? asuint((((1065353216u | _13406) & 2147483647u) == 0u) ? asfloat(1065353216u & _13406) : max(1.0f, asfloat(_13406))) : _13313);
                                _15094 = _13406;
                                _15095 = 0u;
                                _15096 = _13390 ? asuint(mad(asfloat(_13390 ? asuint(_13418) : _13313), asfloat(_13390 ? asuint(_13395) : asuint(_13377)), _13387)) : asuint(_13387);
                            }
                            else
                            {
                                _15094 = _11128;
                                _15095 = 4294967295u;
                                _15096 = _10732;
                            }
                            _13426 = _15094;
                            _13427 = _15095;
                            _13428 = _15096;
                        }
                        bool _13429 = 4294967295u == _13427;
                        bool _13430 = !_13429;
                        uint _13517;
                        uint _13518;
                        if (_11124 || (_11725 ? (_12850 ? (_428 || _13430) : _13430) : true))
                        {
                            _13517 = _13426;
                            _13518 = _13428;
                        }
                        else
                        {
                            float _13437 = 1.0f / abs(asfloat(_10900));
                            float _13438 = 1.0f / _950;
                            float _13441 = 1.0f / abs(asfloat(_10947));
                            float _13442 = abs(_12856);
                            float _13443 = (-0.0f) - _13442;
                            float _13448 = 1.0f / abs(asfloat(_10952));
                            float _13450 = abs(mad(_13443, _13437, 1.0f));
                            float _13451 = abs(mad(_13443, _13438, 1.0f));
                            uint _13455 = asuint(_13450) | asuint(_13451);
                            float _13459 = ((_13455 & 2147483647u) == 0u) ? asfloat(_13455) : min(_13450, _13451);
                            float _13463 = abs(mad(_13443, _13441, 1.0f));
                            uint _13466 = asuint(_13463) | asuint(_13459);
                            float _13470 = ((_13466 & 2147483647u) == 0u) ? asfloat(_13466) : min(_13463, _13459);
                            bool _13472 = _13429 && (_13450 < _13451);
                            float _13480 = 0.001953125f * _13442;
                            float _13485 = abs(mad(_13443, _13448, 1.0f));
                            uint _13488 = asuint(_13485) | asuint(_13470);
                            bool _13494 = _13429 && (_13463 < _13459);
                            bool _13502 = _13429 && (_13485 < _13470);
                            bool _13509 = _13429 && ((((_13488 & 2147483647u) == 0u) ? asfloat(_13488) : min(_13485, _13470)) < _10944);
                            _13517 = (_249 && (_250 && (_10966 || (_11725 && (_12850 ? (_428 ? false : _13509) : _13509))))) ? 1065353216u : asuint(clamp((_13442 == 0.0f) ? 0.0f : _13480, 0.0f, 1.0f));
                            _13518 = (_249 && (_250 && (_11725 && (_12850 ? (_428 ? false : _13502) : _13502)))) ? _10962 : ((_249 && (_250 && (_11725 && (_12850 ? (_428 ? false : _13494) : _13494)))) ? _10929 : ((_249 && (_250 && (_11725 && (_12850 ? (_428 ? false : _13472) : _13472)))) ? _10935 : _10732));
                        }
                        float _13522 = 0.5f + asfloat(_13517);
                        uint _13531 = 1u | _378;
                        uint _13532 = uint(_13522);
                        uint _13537 = ((15u < _13532) ? 15u : _13532) << 8u;
                        heap_rwtex2d(min(asuint(asfloat(_39.Load<uint>((_11814 >> 2u) * 4 + 0))), 999999u))[uint2(_381, _13531)] = asfloat((_13537 | _11831) | uint(mad(255.0f, sqrt(asfloat(_13518)), 0.5f))).xxxx;
                        uint _13548 = min(asuint(asfloat(_39.Load<uint>((_305 >> 2u) * 4 + 0))), 999999u);
                        float4 _13551 = heap_tex2d(_13548).Load(int3(uint2(_11847, _12701), 0u));
                        float _13553 = _13551.x;
                        uint _13554 = asuint(_13553);
                        float4 _13555 = heap_tex2d(_13548).Load(int3(uint2(_11848, _12701), 0u));
                        float _13557 = _13555.x;
                        uint _13558 = asuint(_13557);
                        float4 _13559 = heap_tex2d(_13548).Load(int3(uint2(_11847, _12702), 0u));
                        float _13561 = _13559.x;
                        uint _13562 = asuint(_13561);
                        float4 _13563 = heap_tex2d(_13548).Load(int3(uint2(_11848, _12702), 0u));
                        float _13565 = _13563.x;
                        uint _13566 = asuint(_13565);
                        uint _13570 = (_249 && (_250 && (0.0f == _13553))) ? _10921 : _13554;
                        uint _13574 = (_249 && (_250 && (0.0f == _13557))) ? _10921 : _13558;
                        float _13575 = asfloat(_13574);
                        float _13576 = asfloat(_13570);
                        bool _13577 = _13575 > _13576;
                        bool _13582 = _10886 ? (!_13577) : true;
                        bool _13584 = _10886 ? false : (_13575 < _13576);
                        uint _13587 = _13582 ? (_13584 ? _13574 : _13570) : _13574;
                        uint _13591 = (_249 && (_250 && (0.0f == _13561))) ? _10921 : _13562;
                        float _13592 = asfloat(_13591);
                        float _13593 = asfloat(_13587);
                        bool _13594 = _13592 > _13593;
                        bool _13598 = _10886 ? false : (_13592 < _13593);
                        uint _13603 = (_10886 ? (!_13594) : true) ? (_13598 ? _13591 : _13587) : _13591;
                        uint _13607 = (_249 && (_250 && (0.0f == _13565))) ? _10921 : _13566;
                        float _13608 = asfloat(_13607);
                        float _13609 = asfloat(_13603);
                        bool _13610 = _13608 > _13609;
                        bool _13614 = _10886 ? false : (_13608 < _13609);
                        uint _13615 = _13614 ? 3u : ((_10886 && _13610) ? 3u : (_13598 ? 2u : ((_10886 && _13594) ? 2u : (_13584 ? 1u : (_13582 ? 0u : ((_10886 && _13577) ? 1u : _12702))))));
                        uint _13616 = _13614 ? _13607 : _13603;
                        uint _13648;
                        uint _13649;
                        uint _13650;
                        if (0u != _13615)
                        {
                            float _13623 = 1.0f / abs(asfloat((_10886 ? (!_13610) : true) ? _13616 : _13607));
                            float _13625 = (-0.0f) - abs(_13553);
                            bool _13628 = abs(mad(_13625, _13623, 1.0f)) >= _10944;
                            _13648 = _13628 ? ((_249 && (_250 && (_13628 && (3u == _13615)))) ? _13566 : (_13628 ? ((_249 && (_250 && (_13628 && (2u == _13615)))) ? _13562 : _13558) : _13537)) : _13554;
                            _13649 = _13628 ? ((_13615 & 1u) | _11847) : _11847;
                            _13650 = _13628 ? ((_13628 ? (_13615 >> 1u) : _13616) | _12701) : _12701;
                        }
                        else
                        {
                            _13648 = _13554;
                            _13649 = _11847;
                            _13650 = _12701;
                        }
                        float _13662 = _11129 - asfloat(_13648);
                        float _13663 = 0.5f + float(_13649);
                        float _13664 = 0.5f + float(_13650);
                        float _13665 = 1.0f / _13662;
                        float _13666 = _11064 * _13665;
                        float _13669 = (_11162 || (_13665 == 0.0f)) ? 0.0f : _13666;
                        float4 _13670 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_11099 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_13649, _13650), 0u));
                        uint _13685 = asuint(heap_tex2d(min(asuint(asfloat(_39.Load<uint>((_335 >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_13649, _13650), 0u)).y);
                        float _13686 = _13670.x + _13663;
                        float _13687 = _13670.y + _13664;
                        float _13690 = _11080 * _13686;
                        float _13693 = (_11183 || (_13686 == 0.0f)) ? 0.0f : _13690;
                        float _13695 = _11084 * _13687;
                        float _13698 = (_11188 || (_13687 == 0.0f)) ? 0.0f : _13695;
                        float _13701 = mad(_13693, 2.0f, -1.0f);
                        bool _13706 = abs(_13701) < 1.0f;
                        bool _13708 = abs(mad(_13698, 2.0f, -1.0f)) < 1.0f;
                        float _13714 = (-0.0f) - _13669;
                        float _13715 = (_249 && (_250 && ((2u == (7u & _13685)) || ((1u == (3u & _13685)) || (1u == (1u & (_13685 >> 6u))))))) ? _13714 : _13669;
                        uint _14268;
                        uint _14269;
                        uint _14270;
                        if (_13706 ? (!_13708) : true)
                        {
                            _14268 = 4294967295u;
                            _14269 = _11128;
                            _14270 = _10732;
                        }
                        else
                        {
                            float _13732 = 1.0f / _11132;
                            float _13733 = mad(_11132, _13693, -0.25f);
                            float _13736 = 1.0f + floor(mad(_11072, _13693, -0.5f));
                            float _13737 = 1.0f + floor(mad(_11076, _13698, -0.5f));
                            float _13738 = mad(_11157, _13698, -0.25f);
                            float _13751 = _11080 * _13736;
                            float _13755 = _11084 * _13737;
                            float _13761 = 1.0f / _11157;
                            float _13762 = 1.0f - mad(_11084, _13687, _13698);
                            uint _13768 = asuint(asfloat(_39.Load<uint>((_258 >> 2u) * 4 + 0)));
                            uint4 _13772 = asuint(table_cbv(_13768, 0u));
                            uint4 _13778 = asuint(table_cbv(_13768, 1u));
                            uint4 _13784 = asuint(table_cbv(_13768, 2u));
                            uint4 _13790 = asuint(table_cbv(_13768, 3u));
                            float4 _13797 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 256u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2((_11183 || (_13736 == 0.0f)) ? 0.0f : _13751, (_11188 || (_13737 == 0.0f)) ? 0.0f : _13755));
                            float _13802 = 1.0f + floor(_13733);
                            float _13803 = 1.0f + floor(_13738);
                            uint _13809 = min(asuint(asfloat(_39.Load<uint>((_178 >> 2u) * 4 + 0))), 999999u);
                            float _13847 = _13802 * _13732;
                            float _13852 = _13803 * _13761;
                            float _13857 = _13664 + _13664;
                            float _13858 = _13663 + _13663;
                            float _13859 = 1.0f / _11076;
                            float4 _13862 = heap_tex2d(min(asuint(asfloat(_39.Load<uint>((min((((_89 + 192u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).GatherRed(_56, float2(((_13802 == 0.0f) || (_13732 == 0.0f)) ? 0.0f : _13847, ((_13803 == 0.0f) || (_13761 == 0.0f)) ? 0.0f : _13852));
                            uint _13864 = asuint(_13862.x);
                            uint _13866 = asuint(_13862.y);
                            uint _13868 = asuint(_13862.z);
                            uint _13870 = asuint(_13862.w);
                            float _13872 = (-0.0f) - _13857;
                            float _13873 = mad(_13872, _11084, 1.0f);
                            float _13874 = mad(_13858, _11080, -1.0f);
                            float _13875 = abs(_13715);
                            float _13876 = _13875 * _11060;
                            float _13880 = ((_13875 == 0.0f) || (_11060 == 0.0f)) ? 0.0f : _13876;
                            float _13895 = _13880 * _13859;
                            float _13899 = ((_13880 == 0.0f) || (_13859 == 0.0f)) ? 0.0f : _13895;
                            float _13904 = mad(asfloat(_13778.x), _13701, mad(asfloat(_13778.y), _13762, asfloat(_13778.z)));
                            float _13907 = asfloat(_10940) * asfloat((_249 && (_250 && (_13706 && (_13708 && (0.0f > _13715))))) ? 1090519040u : 1111490560u);
                            float _13908 = frac(_13738);
                            float _13910 = (_13908 >= 1.0f) ? 0.999999940395355224609375f : _13908;
                            float _13911 = frac(_13733);
                            float _13913 = (_13911 >= 1.0f) ? 0.999999940395355224609375f : _13911;
                            float _13915 = mad(asfloat(_13772.x), _13701, mad(asfloat(_13772.y), _13762, asfloat(_13772.z)));
                            float _13917 = mad(asfloat(_13784.x), _13701, mad(asfloat(_13784.y), _13762, asfloat(_13784.z)));
                            float _13918 = _13907 * _13899;
                            float _13922 = ((_13907 == 0.0f) || (_13899 == 0.0f)) ? 0.0f : _13918;
                            float _13923 = 1.0f - _13910;
                            float _13924 = mad(asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_589 >> 2u) * 4 + 0))), _13874, mad(_13873, asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_595 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_601 >> 2u) * 4 + 0)))));
                            float _13925 = mad(asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_572 >> 2u) * 4 + 0))), _13874, mad(_13873, asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_577 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_583 >> 2u) * 4 + 0)))));
                            float _13926 = 1.0f - _13913;
                            float _13927 = mad(asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_608 >> 2u) * 4 + 0))), _13874, mad(_13873, asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_614 >> 2u) * 4 + 0))), asfloat(heap_srv_raw(_13809).Load<uint>(shifted(_13809, (_620 >> 2u) * 4 + 0)))));
                            float _13928 = _13923 * _13913;
                            bool _13929 = _13923 == 0.0f;
                            bool _13930 = _13913 == 0.0f;
                            float _13932 = (_13929 || _13930) ? 0.0f : _13928;
                            float _13933 = _13910 * _13913;
                            bool _13934 = _13910 == 0.0f;
                            float _13936 = (_13934 || _13930) ? 0.0f : _13933;
                            float _13937 = _13926 * _13910;
                            bool _13938 = _13926 == 0.0f;
                            float _13940 = (_13938 || _13934) ? 0.0f : _13937;
                            float _13941 = _13923 * _13926;
                            float _13943 = (_13929 || _13938) ? 0.0f : _13941;
                            float _13944 = abs(_13797.w);
                            float _13945 = _13915 * _13944;
                            bool _13946 = _13915 == 0.0f;
                            bool _13947 = _13944 == 0.0f;
                            float _13950 = abs(_13797.z);
                            float _13951 = _13904 * _13950;
                            bool _13952 = _13904 == 0.0f;
                            bool _13953 = _13950 == 0.0f;
                            float _13956 = _13904 * _13944;
                            float _13959 = abs(_13797.y);
                            float _13960 = _13904 * _13959;
                            bool _13961 = _13959 == 0.0f;
                            float _13964 = _13915 * _13950;
                            float _13967 = (-0.0f) - ((_13946 || _13947) ? 0.0f : _13945);
                            float _13969 = abs(_13797.x);
                            float _13970 = _13904 * _13969;
                            bool _13971 = _13969 == 0.0f;
                            float _13974 = (-0.0f) - ((_13952 || _13947) ? 0.0f : _13956);
                            float _13976 = (-0.0f) - ((_13952 || _13953) ? 0.0f : _13951);
                            float _13978 = _13915 * _13969;
                            float _13981 = _13915 * _13959;
                            float _13984 = (-0.0f) - ((_13952 || _13961) ? 0.0f : _13960);
                            float _13986 = _13917 * _13944;
                            bool _13987 = _13917 == 0.0f;
                            float _13990 = (-0.0f) - ((_13946 || _13953) ? 0.0f : _13964);
                            float _13992 = _13917 * _13950;
                            float _13995 = asfloat(_13790.y);
                            float _13996 = _13995 + mad(_13924, _13875, _13976);
                            float _13997 = (-0.0f) - ((_13952 || _13971) ? 0.0f : _13970);
                            float _13999 = _13917 * _13959;
                            float _14002 = (-0.0f) - ((_13946 || _13961) ? 0.0f : _13981);
                            float _14004 = _13995 + mad(_13924, _13875, _13984);
                            float _14005 = (-0.0f) - ((_13987 || _13953) ? 0.0f : _13992);
                            float _14007 = _13995 + mad(_13924, _13875, _13974);
                            float _14008 = (-0.0f) - _11144;
                            float _14009 = _14008 * _13996;
                            bool _14010 = _14008 == 0.0f;
                            bool _14011 = _13996 == 0.0f;
                            float _14014 = asfloat(_13790.x);
                            float _14015 = _14014 + mad(_13925, _13875, _13990);
                            float _14016 = _13996 * _13996;
                            float _14018 = _13917 * _13969;
                            float _14021 = (-0.0f) - ((_13946 || _13971) ? 0.0f : _13978);
                            float _14023 = (-0.0f) - ((_13987 || _13961) ? 0.0f : _13999);
                            float _14025 = _14008 * _14004;
                            bool _14026 = _14004 == 0.0f;
                            float _14029 = _14014 + mad(_13925, _13875, _14002);
                            float _14030 = _14004 * _14004;
                            float _14032 = _13995 + mad(_13924, _13875, _13997);
                            float _14033 = (-0.0f) - ((_13987 || _13947) ? 0.0f : _13986);
                            float _14035 = _14014 + mad(_13925, _13875, _13967);
                            float _14036 = _14008 * _14007;
                            bool _14037 = _14007 == 0.0f;
                            float _14040 = _14007 * _14007;
                            float _14042 = asfloat(_13790.z);
                            float _14043 = _14042 + mad(_13927, _13875, _14005);
                            float _14044 = (-0.0f) - _11138;
                            float _14047 = (-0.0f) - ((_13987 || _13971) ? 0.0f : _14018);
                            float _14049 = _14014 + mad(_13925, _13875, _14021);
                            float _14050 = _14008 * _14032;
                            bool _14051 = _14032 == 0.0f;
                            float _14054 = _14032 * _14032;
                            float _14056 = _14042 + mad(_13927, _13875, _14023);
                            float _14059 = _14042 + mad(_13927, _13875, _14033);
                            float _14062 = (-0.0f) - _11150;
                            float _14063 = mad(_14062, _14043, mad(_14044, _14015, (_14010 || _14011) ? 0.0f : _14009));
                            float _14065 = _14042 + mad(_13927, _13875, _14047);
                            float _14068 = mad(_14062, _14056, mad(_14044, _14029, (_14010 || _14026) ? 0.0f : _14025));
                            float _14070 = (-0.0f) - _14063;
                            float _14072 = mad(_14062, _14059, mad(_14044, _14035, (_14010 || _14037) ? 0.0f : _14036));
                            float _14074 = mad(_14062, _14065, mad(_14044, _14049, (_14010 || _14051) ? 0.0f : _14050));
                            float _14076 = (-0.0f) - _14068;
                            float _14079 = (-0.0f) - _14072;
                            uint _14082 = (_13868 >> 8u) & 15u;
                            float _14083 = (-0.0f) - _14074;
                            uint _14086 = (_13866 >> 8u) & 15u;
                            uint _14089 = (_13870 >> 8u) & 15u;
                            uint _14092 = (_13864 >> 8u) & 15u;
                            float _14107 = asfloat((_249 && (_250 && (_13706 && (_13708 && ((0u != _14082) && (sqrt(mad(_14070, _14063, mad(_14043, _14043, mad(_14015, _14015, _14011 ? 0.0f : _14016)))) < _13922)))))) ? 1065353216u : 0u);
                            float _14108 = _13932 * _14107;
                            float _14112 = ((_13932 == 0.0f) || (_14107 == 0.0f)) ? 0.0f : _14108;
                            float _14126 = asfloat((_249 && (_250 && (_13706 && (_13708 && ((0u != _14086) && (sqrt(mad(_14076, _14068, mad(_14056, _14056, mad(_14029, _14029, _14026 ? 0.0f : _14030)))) < _13922)))))) ? 1065353216u : 0u);
                            float _14127 = _13936 * _14126;
                            float _14131 = ((_13936 == 0.0f) || (_14126 == 0.0f)) ? 0.0f : _14127;
                            float _14138 = asfloat((_249 && (_250 && (_13706 && (_13708 && ((0u != _14089) && (sqrt(mad(_14079, _14072, mad(_14059, _14059, mad(_14035, _14035, _14037 ? 0.0f : _14040)))) < _13922)))))) ? 1065353216u : 0u);
                            float _14139 = _13943 * _14138;
                            float _14143 = ((_13943 == 0.0f) || (_14138 == 0.0f)) ? 0.0f : _14139;
                            float _14145 = asfloat((_249 && (_250 && (_13706 && (_13708 && ((0u != _14092) && (sqrt(mad(_14083, _14074, mad(_14065, _14065, mad(_14049, _14049, _14051 ? 0.0f : _14054)))) < _13922)))))) ? 1065353216u : 0u);
                            float _14147 = _13940 * _14145;
                            float _14151 = ((_13940 == 0.0f) || (_14145 == 0.0f)) ? 0.0f : _14147;
                            float _14152 = mad(_13943, _14138, _14112) + mad(_13940, _14145, _14131);
                            uint _15091;
                            uint _15092;
                            uint _15093;
                            if (9.9999997473787516355514526367188e-05f < _14152)
                            {
                                float _14154 = 1.0f / _14152;
                                float _14156 = float(_13868 & 255u);
                                float _14158 = float(_13870 & 255u);
                                float _14160 = float(_13866 & 255u);
                                float _14162 = float(_14082 & 255u);
                                float _14164 = float(_13864 & 255u);
                                float _14165 = 0.0039215688593685626983642578125f * _14156;
                                float _14167 = (_14156 == 0.0f) ? 0.0f : _14165;
                                float _14168 = 0.0039215688593685626983642578125f * _14158;
                                float _14170 = (_14158 == 0.0f) ? 0.0f : _14168;
                                float _14173 = 0.0039215688593685626983642578125f * _14160;
                                float _14175 = (_14160 == 0.0f) ? 0.0f : _14173;
                                float _14176 = _14154 * _14112;
                                bool _14177 = _14154 == 0.0f;
                                float _14180 = (_14177 || (_14112 == 0.0f)) ? 0.0f : _14176;
                                float _14181 = _14167 * _14167;
                                float _14183 = (_14167 == 0.0f) ? 0.0f : _14181;
                                float _14184 = _14170 * _14170;
                                float _14187 = _14154 * _14143;
                                float _14190 = (_14177 || (_14143 == 0.0f)) ? 0.0f : _14187;
                                float _14193 = _14162 * _14180;
                                bool _14195 = _14180 == 0.0f;
                                float _14198 = _14183 * _14180;
                                float _14202 = 0.0039215688593685626983642578125f * _14164;
                                float _14204 = (_14164 == 0.0f) ? 0.0f : _14202;
                                float _14205 = _14175 * _14175;
                                float _14208 = _14154 * _14131;
                                float _14211 = (_14177 || (_14131 == 0.0f)) ? 0.0f : _14208;
                                float _14215 = float(_14092 & 255u);
                                float _14217 = _14204 * _14204;
                                float _14220 = _14154 * _14151;
                                float _14223 = (_14177 || (_14151 == 0.0f)) ? 0.0f : _14220;
                                uint _14224 = asuint(_14223);
                                float _14227 = mad(_14215, _14223, mad(float(_14086 & 255u), _14211, mad(float(_14089 & 255u), _14190, ((_14162 == 0.0f) || _14195) ? 0.0f : _14193)));
                                float _14229 = mad((_14204 == 0.0f) ? 0.0f : _14217, _14223, mad((_14175 == 0.0f) ? 0.0f : _14205, _14211, mad((_14170 == 0.0f) ? 0.0f : _14184, _14190, ((_14183 == 0.0f) || _14195) ? 0.0f : _14198)));
                                bool _14232 = _11124 || (_426 && _428);
                                float _14233 = 1.0f + _14227;
                                uint _14235 = _14232 ? asuint(_14233) : _14224;
                                float _14237 = asfloat(_10732) - _14229;
                                uint _14242 = _14235 | _10815;
                                uint _14248 = _14232 ? asuint(((_14242 & 2147483647u) == 0u) ? asfloat(_14242) : min(asfloat(_14235), _11722)) : asuint(_14227);
                                float _14260 = 1.0f / asfloat(_14232 ? asuint((((1065353216u | _14248) & 2147483647u) == 0u) ? asfloat(1065353216u & _14248) : max(1.0f, asfloat(_14248))) : _14224);
                                _15091 = 0u;
                                _15092 = _14248;
                                _15093 = _14232 ? asuint(mad(asfloat(_14232 ? asuint(_14260) : _14224), asfloat(_14232 ? asuint(_14237) : asuint(_14215)), _14229)) : asuint(_14229);
                            }
                            else
                            {
                                _15091 = 4294967295u;
                                _15092 = _11128;
                                _15093 = _10732;
                            }
                            _14268 = _15091;
                            _14269 = _15092;
                            _14270 = _15093;
                        }
                        bool _14271 = 4294967295u == _14268;
                        bool _14272 = !_14271;
                        uint _14359;
                        uint _14360;
                        if (_11124 || (_11725 ? (_426 ? (_428 || _14272) : _14272) : true))
                        {
                            _14359 = _14269;
                            _14360 = _14270;
                        }
                        else
                        {
                            float _14277 = 1.0f / _950;
                            float _14280 = 1.0f / abs(asfloat(_10900));
                            float _14283 = 1.0f / abs(asfloat(_10947));
                            float _14284 = abs(_13715);
                            float _14285 = (-0.0f) - _14284;
                            float _14289 = 1.0f / abs(asfloat(_10952));
                            float _14292 = abs(mad(_14285, _14280, 1.0f));
                            float _14293 = abs(mad(_14285, _14277, 1.0f));
                            uint _14297 = asuint(_14292) | asuint(_14293);
                            float _14301 = ((_14297 & 2147483647u) == 0u) ? asfloat(_14297) : min(_14292, _14293);
                            float _14305 = abs(mad(_14285, _14283, 1.0f));
                            uint _14308 = asuint(_14305) | asuint(_14301);
                            float _14312 = ((_14308 & 2147483647u) == 0u) ? asfloat(_14308) : min(_14305, _14301);
                            bool _14314 = _14271 && (_14292 < _14293);
                            float _14322 = abs(mad(_14285, _14289, 1.0f));
                            uint _14325 = asuint(_14322) | asuint(_14312);
                            bool _14331 = _14271 && (_14305 < _14301);
                            float _14339 = 0.001953125f * _14284;
                            bool _14344 = _14271 && (_14322 < _14312);
                            bool _14351 = _14271 && ((((_14325 & 2147483647u) == 0u) ? asfloat(_14325) : min(_14322, _14312)) < _10944);
                            _14359 = (_249 && (_250 && (_10966 || (_11725 && (_426 ? (_428 ? false : _14351) : _14351))))) ? 1065353216u : asuint(clamp((_14284 == 0.0f) ? 0.0f : _14339, 0.0f, 1.0f));
                            _14360 = (_249 && (_250 && (_11725 && (_426 ? (_428 ? false : _14344) : _14344)))) ? _10962 : ((_249 && (_250 && (_11725 && (_426 ? (_428 ? false : _14331) : _14331)))) ? _10929 : ((_249 && (_250 && (_11725 && (_426 ? (_428 ? false : _14314) : _14314)))) ? _10935 : _10732));
                        }
                        float _14364 = 0.5f + asfloat(_14359);
                        uint _14373 = uint(_14364);
                        heap_rwtex2d(min(asuint(asfloat(_39.Load<uint>((_11814 >> 2u) * 4 + 0))), 999999u))[uint2(_12689, _13531)] = asfloat(((((15u < _14373) ? 15u : _14373) << 8u) | _11831) | uint(mad(255.0f, sqrt(asfloat(_14360)), 0.5f))).xxxx;
                    }
                    _14992 = _15370;
                }
                else
                {
                    _14992 = _15361;
                }
                if (_14992)
                {
                    return;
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
