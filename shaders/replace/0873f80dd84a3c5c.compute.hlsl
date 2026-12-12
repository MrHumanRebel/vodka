// 0873f80dd84a3c5c, compute: (name not recorded).
//
// The layer's translation of the console program with its query sites as host ray queries (the translator's
// substitution of the walks, emit/sites.rs, by the program's entry in emit/sites/table.rs), turned into
// HLSL (dxil-spirv, then SPIRV-Cross) with its bindings restored as
// the translation makes them (README "Bindings"): heap views through ResourceDescriptorHeap typed as the
// translation's handles, at the slots it reads from the table lists (t252 space1), with this host's view
// heap clamps (null slot 999999); user data b0 space0, 20 dwords as the translation without a table entry
// numbers them (the substituted translation numbers every dword the code reads the same); each RayQuery
// with the flags the DXIL allocates it with; [WaveSize(32)] [numthreads(32, 1, 1)]; the structure views in
// 0873f80dd84a3c5c.compute.views (view 0 at t248 space1, table at root parameter 1 dword 32; view 1 at t249
// space1, table at root parameter 1 dword 8). Every name is a number of the decompile. Each TraceRayInline
// is marked with its site.
//
// The reading of the sites (the comments of the program's entry in emit/sites/table.rs):
//
// CS_RaytraceShadows_Mixed (wave32, 64-bit node test). Per thread a shadow ray from the
// pixel's position, moved along its normal by a distance h the pixel's record holds,
// towards the light (direction the negated constant vector at +0x110 of the constant
// buffer at table +0, the same in every lane; t max a root constant; t min a hundredth
// of h, in v7, which no walk writes). By a uniform root constant either the first
// structure's query, then the second structure's for the lanes it missed that the
// shadow test before it does not settle; or the second structure's query alone. Each
// walk keeps the committed triangle's node pointer (0 before the walk), leaves at the
// first commit, and the code after it reads the pointer only to form 0 for none, 1 for
// a triangle and 2 for another node type (its bit 2) and to test that against 0. The
// node tests' descriptors are constants made in the walk; the nodes' addresses are the
// view's base address shifted plus the node pointer.
//
// Site 1 (entry 0x6e0):
//   First structure: view at table +0x80 (s[0:3], loaded at 0x62c); the root
//   pointer loaded at 0x6b0 from header +48. Entered at 0x6e0 (from 0x6d4); 0x6d8,
//   which puts EXEC back, only by the back edge from 0xddc; leaves to 0xde0, which
//   puts back the EXEC saved before the walk. Ray as the node test at 0x930 names
//   it, copied from the prologue's before E. Instance mask: bit 31 of the
//   instance's +48 (0xa78), mask bit 7. The cull multiplier at 0xbe8 is 0: no
//   culling. No opaque test on the triangle path (force opaque); a commit ends the
//   lane's walk (0xca0: accept the first hit). A triangle is taken at
//   v7 <= t (0xc80) and t < t max. The committed pointer is v15.
//
// Site 2 (entry 0xf30):
//   Second structure, alone: view at table +0x20 (s[4:7], loaded at 0x5dc); the
//   root pointer loaded at 0xec0. Entered at 0xf30 (from 0xf24); 0xf28 only by the
//   back edge from 0x162c; leaves to 0x1630, which puts EXEC back. Node test at
//   0x1180. Mask: bit 30 (0x12c8), mask bit 6. The cull multiplier at 0x1438 is 1:
//   a negative denominator, a back face, is rejected: cull back faces. Force opaque,
//   first hit as the first walk; t min v7 (0x14d0). The committed pointer is v14.
//
// Site 3 (entry 0x1660):
//   Second structure after the first: the same view load as the site before; the
//   root pointer loaded at 0xe30. Entered at 0x1660 (from 0xe8c); 0x1658 only by
//   the back edge from 0x1d6c; leaves to 0x1d70, which puts EXEC back. Node test at
//   0x18b0. Mask bit 30 (0x19f8); cull multiplier 1 (0x1b78): cull back faces; t min
//   v7 (0x1c10). The committed pointer is v14. This walk writes registers the first
//   one writes, among them v15; the lanes that hit at the first site skip this one
//   and read the first site's v15 after it.

static uint _1420;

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

groupshared uint _50[512];
static RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> _1226;
static RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> _1240;
static RayQuery<RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES | RAY_FLAG_SKIP_PROCEDURAL_PRIMITIVES> _1353;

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
    uint _68 = WaveReadLaneFirst(gl_LocalInvocationIndex);
    uint _74 = ((_68 & 4294967264u) + WaveGetLaneIndex()) % 32u;
    uint4 _79 = asuint(_46_m0[1u]);
    uint _80 = _79.y;
    uint _105 = WaveReadLaneFirst(asuint(heap_Buffer_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_80 + 64u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(min((gl_WorkGroupID.x + asuint(_46_m0[3u]).x), 134217727u)).x));
    uint _112 = _79.z;
    uint _113 = _79.x;
    uint4 _117 = asuint(_46_m0[2u]);
    if (((_105 >> 27u) + 4294967295u) >= _74)
    {
        uint _155 = asuint(heap_Buffer_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_80 + 96u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(min(((_105 & 134217727u) + _74), 134217727u)).x);
        uint _157 = _155 >> 16u;
        uint _159 = 65535u & _155;
        uint _175 = (((_155 & 255u) | (((_155 >> 8u) & 255u) << 8u)) | ((_157 & 255u) << 16u)) | (((_157 >> 8u) & 255u) << 24u);
        uint _176 = _175 & 65535u;
        uint _178 = (_175 >> 16u) & 65535u;
        uint _183 = asuint(heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_80 + 192u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_176, _178), 0u)).x);
        uint _258;
        if (_112 != 0u)
        {
            uint _1438;
            if (_112 != 1u)
            {
                uint _243 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _245 = (_243 >> 31u) != 0u;
                uint _249 = min((_245 ? 606783u : _243), 999999u);
                _1438 = asuint(asfloat(heap_ByteAddressBuffer(_249).Load<uint>((min(((_245 ? (_243 << 4u) : 0u) + 32u), 2147483584u) >> 2u) * 4 + 0)));
            }
            else
            {
                uint _220 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _222 = (_220 >> 31u) != 0u;
                uint _226 = min((_222 ? 606783u : _220), 999999u);
                _1438 = asuint(asfloat(heap_ByteAddressBuffer(_226).Load<uint>((min(((_222 ? (_220 << 4u) : 0u) + 16u), 2147483584u) >> 2u) * 4 + 0)));
            }
            _258 = _1438;
        }
        else
        {
            uint _193 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _196 = (_193 >> 31u) != 0u;
            uint _202 = min((_196 ? 606783u : _193), 999999u);
            _258 = asuint(asfloat(heap_ByteAddressBuffer(_202).Load<uint>((min((_196 ? (_193 << 4u) : 0u), 2147483584u) >> 2u) * 4 + 0)));
        }
        uint _331;
        if (_112 == 0u)
        {
            uint _315 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _317 = (_315 >> 31u) != 0u;
            uint _321 = min((_317 ? 606783u : _315), 999999u);
            _331 = asuint(asfloat(heap_ByteAddressBuffer(_321).Load<uint>((min(((_317 ? (_315 << 4u) : 0u) + 48u), 2147483584u) >> 2u) * 4 + 0)));
        }
        else
        {
            uint _1437;
            if (_112 != 1u)
            {
                uint _291 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _293 = (_291 >> 31u) != 0u;
                uint _297 = min((_293 ? 606783u : _291), 999999u);
                _1437 = asuint(asfloat(heap_ByteAddressBuffer(_297).Load<uint>((min(((_293 ? (_291 << 4u) : 0u) + 80u), 2147483584u) >> 2u) * 4 + 0)));
            }
            else
            {
                uint _268 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                bool _270 = (_268 >> 31u) != 0u;
                uint _274 = min((_270 ? 606783u : _268), 999999u);
                _1437 = asuint(asfloat(heap_ByteAddressBuffer(_274).Load<uint>((min(((_270 ? (_268 << 4u) : 0u) + 64u), 2147483584u) >> 2u) * 4 + 0)));
            }
            _331 = _1437;
        }
        uint _449;
        uint _450;
        if (asfloat(_258) == asfloat(_331))
        {
            _449 = _159;
            _450 = _157;
        }
        else
        {
            uint _337 = (_112 << 4u) | 8u;
            uint _338 = (_112 + 3u) << 4u;
            uint _347 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _349 = (_347 >> 31u) != 0u;
            uint _352 = _349 ? (_347 << 4u) : 0u;
            uint _353 = min((_349 ? 606783u : _347), 999999u);
            float _362 = asfloat(heap_ByteAddressBuffer(_353).Load<uint>((min((_352 + (_337 & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _370 = asfloat(heap_ByteAddressBuffer(_353).Load<uint>((min((_352 + ((_337 + 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _377 = asfloat(heap_ByteAddressBuffer(_353).Load<uint>((min((_352 + (_338 & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _385 = asfloat(heap_ByteAddressBuffer(_353).Load<uint>((min((_352 + ((_338 + 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0));
            float _386 = _385 * _370;
            float _392 = _377 * _362;
            uint _400 = (_112 + 32u) << 4u;
            uint _419 = uint(round(((_385 == 0.0f) || (_370 == 0.0f)) ? 0.0f : _386)) * _157;
            uint _421 = uint(round(((_377 == 0.0f) || (_362 == 0.0f)) ? 0.0f : _392)) * _159;
            uint _424 = 1013904223u + (_419 * 1664525u);
            uint _428 = 1013904223u + ((_424 + _421) * 1664525u);
            uint _431 = (_428 * 1664525u) + _424;
            uint _433 = (_431 >> 16u) ^ _431;
            uint _436 = ((_428 >> 16u) ^ _428) + (_433 * 1664525u);
            uint _438 = (_436 * 1664525u) + _433;
            _449 = (1u & (((_436 >> 16u) ^ _436) + asuint(asfloat(heap_ByteAddressBuffer(_353).Load<uint>((min((_352 + (_400 & 4294967292u)), 2147483584u) >> 2u) * 4 + 0))))) + _421;
            _450 = (1u & (((_438 >> 16u) ^ _438) + asuint(asfloat(heap_ByteAddressBuffer(_353).Load<uint>((min((_352 + ((_400 + 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0))))) + _419;
        }
        bool _453 = 4294967295u != _183;
        bool _454 = 2281701376u == (2818572288u & _183);
        if (!(_453 ? (!_454) : true))
        {
            uint _464 = min((((_80 + 256u) >> 5u) << 2u), 2147483584u);
            uint _482 = asuint(asfloat(table_lists.Load<uint>((min((((_113 + 4128u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            bool _484 = (_482 >> 31u) != 0u;
            uint _488 = min((_484 ? 606783u : _482), 999999u);
            uint _506 = asuint(asfloat(table_lists.Load<uint>((min((((_80 + 160u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            uint _507 = min(_506, 999999u);
            uint _517 = asuint(asfloat(view_shifts.Load<uint>((min((min(_506, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
            float _542 = float(_450) + 0.5f;
            float _544 = _542 * 2.0f;
            float _546 = float(_449) + 0.5f;
            float _547 = _546 * 2.0f;
            float _548 = mad(0.0004884005174972116947174072265625f, float(4095u & _183), -1.0f);
            float _551 = mad(0.0004884005174972116947174072265625f, float((_183 >> 12u) & 4095u), -1.0f);
            float _552 = mad(asfloat(heap_ByteAddressBuffer(_488).Load<uint>((min(((_484 ? (_482 << 4u) : 0u) + ((_112 << 4u) & 4294967292u)), 2147483584u) >> 2u) * 4 + 0)), float(_157), float(_159));
            uint _553 = 40u + _517;
            uint _562 = 44u + _517;
            uint _571 = 48u + _517;
            float4 _579 = heap_Texture2D_float4(min(asuint(asfloat(table_lists.Load<uint>((min((((_80 + 224u) >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0))), 999999u)).Load(int3(uint2(_176, _178), 0u));
            float _581 = _579.x;
            float _583 = 1.0f - abs(_548);
            uint _585 = 76u + _517;
            uint _594 = 80u + _517;
            float _602 = 3.0f * _552;
            uint _606 = 16u + _517;
            uint _614 = 20u + _517;
            uint _623 = 24u + _517;
            uint _631 = 28u + _517;
            uint _640 = 32u + _517;
            uint _648 = 36u + _517;
            float _658 = _583 - abs(_551);
            uint _666 = min((((_80 + 288u) >> 5u) << 2u), 2147483584u);
            uint _671 = asuint(asfloat(table_lists.Load<uint>((_666 >> 2u) * 4 + 0)));
            bool _673 = (_671 >> 31u) != 0u;
            uint _676 = _673 ? (_671 << 4u) : 0u;
            uint _677 = min((_673 ? 606783u : _671), 999999u);
            uint _682 = min((_676 + 592u), 2147483584u) >> 2u;
            float4 _695 = asfloat(uint4(heap_ByteAddressBuffer(_677).Load<uint>(_682 * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_682 + 1u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_682 + 2u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_682 + 3u) * 4 + 0)));
            float _696 = _695.x;
            float _697 = _695.y;
            float _698 = _695.z;
            float _699 = _695.w;
            uint _703 = min((_676 + 608u), 2147483584u) >> 2u;
            float4 _716 = asfloat(uint4(heap_ByteAddressBuffer(_677).Load<uint>(_703 * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_703 + 1u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_703 + 2u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_703 + 3u) * 4 + 0)));
            uint _724 = min((_676 + 624u), 2147483584u) >> 2u;
            float4 _737 = asfloat(uint4(heap_ByteAddressBuffer(_677).Load<uint>(_724 * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_724 + 1u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_724 + 2u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_724 + 3u) * 4 + 0)));
            uint _745 = min((_676 + 640u), 2147483584u) >> 2u;
            float4 _758 = asfloat(uint4(heap_ByteAddressBuffer(_677).Load<uint>(_745 * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_745 + 1u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_745 + 2u) * 4 + 0), heap_ByteAddressBuffer(_677).Load<uint>((_745 + 3u) * 4 + 0)));
            float _763 = (-0.0f) - _658;
            float _771 = clamp(((asuint(_763) & 2147483647u) == 0u) ? _763 : max(_763, _763), 0.0f, 1.0f);
            uint _772 = min(uint((_552 == 0.0f) ? 0.0f : _602), 134217727u);
            float4 _773 = heap_RWBuffer_float4(min(asuint(asfloat(table_lists.Load<uint>((_464 >> 2u) * 4 + 0))), 999999u))[_772].xxxx;
            uint _775 = asuint(_773.x);
            float _778 = (-0.0f) - _771;
            float _783 = ((_453 && (_454 && (0.0f <= _548))) ? _778 : _771) + _548;
            float _784 = (-0.0f) - _544;
            float _785 = mad(_784, asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_594 < _517) ? 80u : _594), 2147483584u) >> 2u) * 4 + 0)), 1.0f);
            float _786 = mad(_547, asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_585 < _517) ? 76u : _585), 2147483584u) >> 2u) * 4 + 0)), -1.0f);
            float _787 = ((_453 && (_454 && (0.0f <= _551))) ? _778 : _771) + _551;
            float _791 = _787 * _787;
            bool _792 = _787 == 0.0f;
            float _794 = mad(asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_631 < _517) ? 28u : _631), 2147483584u) >> 2u) * 4 + 0)), _786, mad(_785, asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_640 < _517) ? 32u : _640), 2147483584u) >> 2u) * 4 + 0)), asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_648 < _517) ? 36u : _648), 2147483584u) >> 2u) * 4 + 0))));
            float _795 = mad(asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_606 < _517) ? 16u : _606), 2147483584u) >> 2u) * 4 + 0)), _786, mad(_785, asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_614 < _517) ? 20u : _614), 2147483584u) >> 2u) * 4 + 0)), asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_623 < _517) ? 24u : _623), 2147483584u) >> 2u) * 4 + 0))));
            float _796 = mad(asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_553 < _517) ? 40u : _553), 2147483584u) >> 2u) * 4 + 0)), _786, mad(_785, asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_562 < _517) ? 44u : _562), 2147483584u) >> 2u) * 4 + 0)), asfloat(heap_ByteAddressBuffer(_507).Load<uint>((min(((_571 < _517) ? 48u : _571), 2147483584u) >> 2u) * 4 + 0))));
            float _798 = _794 * _794;
            bool _799 = _794 == 0.0f;
            float _803 = rsqrt(mad(_658, _658, mad(_783, _783, _792 ? 0.0f : _791)));
            float _805 = rsqrt(mad(_796, _796, mad(_795, _795, _799 ? 0.0f : _798)));
            float _806 = _787 * _803;
            bool _807 = _803 == 0.0f;
            float _809 = (_792 || _807) ? 0.0f : _806;
            float _810 = _783 * _803;
            float _813 = ((_783 == 0.0f) || _807) ? 0.0f : _810;
            float _814 = _803 * _658;
            float _817 = (_807 || (_658 == 0.0f)) ? 0.0f : _814;
            float _818 = _805 * _794;
            bool _819 = _805 == 0.0f;
            float _821 = (_819 || _799) ? 0.0f : _818;
            float _822 = _805 * _795;
            bool _823 = _795 == 0.0f;
            float _826 = _805 * _796;
            bool _827 = _796 == 0.0f;
            float _830 = _821 * _809;
            bool _832 = _809 == 0.0f;
            float _837 = mad((_819 || _827) ? 0.0f : _826, _817, mad((_819 || _823) ? 0.0f : _822, _813, ((_821 == 0.0f) || _832) ? 0.0f : _830)) * 2.0f;
            float _838 = _837 * _809;
            bool _839 = _837 == 0.0f;
            float _842 = _837 * _817;
            float _846 = _837 * _813;
            float _850 = (-0.0f) - ((_839 || _832) ? 0.0f : _838);
            float _852 = (-0.0f) - ((_839 || (_817 == 0.0f)) ? 0.0f : _842);
            float _854 = (-0.0f) - ((_839 || (_813 == 0.0f)) ? 0.0f : _846);
            float _856 = _581 * _795;
            bool _857 = _581 == 0.0f;
            float _860 = _581 * _794;
            float _863 = _581 * _796;
            uint _866 = 32767u & _775;
            uint _871 = 4160749568u & _775;
            float2 _874 = spvUnpackHalf2x16(_866);
            float _875 = _874.x;
            float _876 = mad(_875, mad(_805, _795, _854), (_857 || _823) ? 0.0f : _856);
            float _877 = float((_775 >> 16u) & 2047u);
            uint _878 = asuint(_877);
            float _879 = mad(_875, mad(_805, _794, _850), (_857 || _799) ? 0.0f : _860);
            float _880 = mad(_875, mad(_805, _796, _852), (_857 || _827) ? 0.0f : _863);
            uint _881 = _866 & 65535u;
            float2 _882 = spvUnpackHalf2x16(_881);
            float _883 = _882.x;
            float _884 = _696 * _876;
            bool _886 = _876 == 0.0f;
            float _889 = _699 * _876;
            float _897 = _758.x + mad(_737.x, _880, mad(_716.x, _879, ((_696 == 0.0f) || _886) ? 0.0f : _884));
            float _898 = _758.w + mad(_737.w, _880, mad(_716.w, _879, ((_699 == 0.0f) || _886) ? 0.0f : _889));
            uint _922;
            if (abs(_897) < _898)
            {
                float _901 = _697 * _876;
                float _905 = _698 * _876;
                float _913 = _758.y + mad(_737.y, _880, mad(_716.y, _879, ((_697 == 0.0f) || _886) ? 0.0f : _901));
                float _914 = _758.z + mad(_737.z, _880, mad(_716.z, _879, ((_698 == 0.0f) || _886) ? 0.0f : _905));
                _922 = (_453 && (_454 && ((abs(_913) < _898) && (0.0f <= _914)))) ? 4294967295u : 0u;
            }
            else
            {
                _922 = 0u;
            }
            uint _1121;
            if (_79.w != 0u)
            {
                _1121 = _922;
            }
            else
            {
                uint _928 = asuint(asfloat(table_lists.Load<uint>((_666 >> 2u) * 4 + 0)));
                bool _930 = (_928 >> 31u) != 0u;
                uint _933 = _930 ? (_928 << 4u) : 0u;
                uint _934 = min((_930 ? 606783u : _928), 999999u);
                uint _937 = min(_933, 2147483584u) >> 2u;
                float2 _944 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_937 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_937 + 1u) * 4 + 0)));
                float _945 = _944.x;
                float _946 = _944.y;
                uint _949 = min((_933 + 16u), 2147483584u) >> 2u;
                float2 _956 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_949 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_949 + 1u) * 4 + 0)));
                uint _961 = min((_933 + 32u), 2147483584u) >> 2u;
                float2 _968 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_961 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_961 + 1u) * 4 + 0)));
                uint _974 = min((_933 + 144u), 2147483584u) >> 2u;
                float2 _981 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_974 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_974 + 1u) * 4 + 0)));
                uint _986 = min((_933 + 160u), 2147483584u) >> 2u;
                float2 _993 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_986 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_986 + 1u) * 4 + 0)));
                uint _999 = min((_933 + 176u), 2147483584u) >> 2u;
                float2 _1006 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_999 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_999 + 1u) * 4 + 0)));
                uint _1012 = min((_933 + 208u), 2147483584u) >> 2u;
                float2 _1019 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_1012 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_1012 + 1u) * 4 + 0)));
                uint _1024 = min((_933 + 224u), 2147483584u) >> 2u;
                float2 _1031 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_1024 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_1024 + 1u) * 4 + 0)));
                uint _1037 = min((_933 + 240u), 2147483584u) >> 2u;
                float2 _1044 = asfloat(uint2(heap_ByteAddressBuffer(_934).Load<uint>(_1037 * 4 + 0), heap_ByteAddressBuffer(_934).Load<uint>((_1037 + 1u) * 4 + 0)));
                float _1047 = _945 * _876;
                float _1051 = _946 * _876;
                float _1057 = mad(_968.x, _880, mad(_956.x, _879, ((_945 == 0.0f) || _886) ? 0.0f : _1047));
                float _1058 = mad(_968.y, _880, mad(_956.y, _879, ((_946 == 0.0f) || _886) ? 0.0f : _1051));
                float _1065 = abs(mad(_981.x, _1057, _1019.x));
                float _1066 = abs(mad(_981.y, _1058, _1019.y));
                uint _1068 = asuint(_1065);
                uint _1069 = asuint(_1066);
                float _1075 = (((_1068 | _1069) & 2147483647u) == 0u) ? asfloat(_1068 & _1069) : max(_1065, _1066);
                float _1077 = abs(mad(_1006.x, _1057, _1044.x));
                float _1078 = abs(mad(_1006.y, _1058, _1044.y));
                uint _1080 = asuint(_1077);
                uint _1081 = asuint(_1078);
                float _1087 = (((_1080 | _1081) & 2147483647u) == 0u) ? asfloat(_1080 & _1081) : max(_1077, _1078);
                float _1089 = abs(mad(_993.x, _1057, _1031.x));
                float _1090 = abs(mad(_993.y, _1058, _1031.y));
                uint _1092 = asuint(_1089);
                uint _1093 = asuint(_1090);
                float _1099 = (((_1092 | _1093) & 2147483647u) == 0u) ? asfloat(_1092 & _1093) : max(_1089, _1090);
                uint _1102 = asuint(_1075) | asuint(_1099);
                float _1106 = ((_1102 & 2147483647u) == 0u) ? asfloat(_1102) : min(_1075, _1099);
                uint _1109 = asuint(_1106) | asuint(_1087);
                _1121 = (_453 && (_454 && (1.0f > mad(((_1109 & 2147483647u) == 0u) ? asfloat(_1109) : min(_1106, _1087), 16.666667938232421875f, -7.0f)))) ? 4294967295u : 0u;
            }
            bool _1122 = 4294967295u == _922;
            bool _1123 = _117.y == 0u;
            bool _1124 = 4294967295u == _1121;
            if (!(_1122 ? _1124 : (_1124 && _1123)))
            {
                uint _1134 = asuint(asfloat(table_lists.Load<uint>((min(((_80 >> 5u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                uint _1135 = min(_1134, 999999u);
                uint _1144 = asuint(asfloat(view_shifts.Load<uint>((min((min(_1134, 2097151u) << 2u), 2147483584u) >> 2u) * 4 + 0)));
                float _1145 = 0.00999999977648258209228515625f * _883;
                // Clamp the ray start to +0 but keep NaN for the ordered interval test.
                float _1148 = (_1145 > 0.0f || isnan(_1145)) ? _1145 : 0.0f;
                float _1149 = float(_117.x);
                uint _1150 = 272u + _1144;
                uint _1159 = 276u + _1144;
                uint _1168 = 280u + _1144;
                float _1177 = 0.0f - asfloat(heap_ByteAddressBuffer(_1135).Load<uint>((min(((_1150 < _1144) ? 272u : _1150), 2147483584u) >> 2u) * 4 + 0));
                float _1178 = 0.0f - asfloat(heap_ByteAddressBuffer(_1135).Load<uint>((min(((_1159 < _1144) ? 276u : _1159), 2147483584u) >> 2u) * 4 + 0));
                float _1179 = 0.0f - asfloat(heap_ByteAddressBuffer(_1135).Load<uint>((min(((_1168 < _1144) ? 280u : _1168), 2147483584u) >> 2u) * 4 + 0));
                uint _1379;
                uint _1380;
                uint _1381;
                bool _1418;
                if (_1124 ? false : _1123)
                {
                    _50[(countbits((WaveGetLaneIndex() >= 32u) ? 4294967295u : ((1u << (WaveGetLaneIndex() & 31u)) - 1u)) << 2u) >> 2u] = 4294967295u;
                    bool _1359;
                    if (((((((_1148 <= _1149) && (!(isnan(_876) || isnan(_876)))) && (!(isnan(_879) || isnan(_879)))) && (!(isnan(_880) || isnan(_880)))) && (!(isnan(_1177) || isnan(_1177)))) && (!(isnan(_1178) || isnan(_1178)))) && (!(isnan(_1179) || isnan(_1179))))
                    {
                        RayDesc _6ident = {float3(_876, _879, _880), _1148, float3(_1177, _1178, _1179), _1149};
                        // One of sites 2, 3 (not told apart: the same structure view 1, flags RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES, mask 0x40).
                        _1353.TraceRayInline(_40, 21u, 64u, _6ident);
                        bool _1356;
                        do
                        {
                            _1356 = _1353.Proceed();
                        } while (_1356);
                        uint _1357 = _1353.CommittedStatus();
                        _1359 = _1357 == 1u;
                    }
                    else
                    {
                        _1359 = false;
                    }
                    uint _1360 = uint(_1359);
                    bool _1362 = 4u > (4u & _1360);
                    bool _1370 = 0u != _1360;
                    uint _1422;
                    uint _1425;
                    uint _1428;
                    bool _1441;
                    if (0u != ((_453 && (_454 && (_1122 ? (_1124 ? false : _1370) : (_1124 ? (_1123 ? false : _1370) : _1370)))) ? ((_453 && (_454 && (_1122 ? (_1124 ? false : _1362) : (_1124 ? (_1123 ? false : _1362) : _1362)))) ? 1u : 2u) : 0u))
                    {
                        _1422 = _866;
                        _1425 = _871;
                        _1428 = _878;
                        _1441 = true;
                    }
                    else
                    {
                        _1422 = _1420;
                        _1425 = _1420;
                        _1428 = _1420;
                        _1441 = false;
                    }
                    _1379 = _1422;
                    _1380 = _1425;
                    _1381 = _1428;
                    _1418 = _1441;
                }
                else
                {
                    uint _1190 = (countbits((WaveGetLaneIndex() >= 32u) ? 4294967295u : ((1u << (WaveGetLaneIndex() & 31u)) - 1u)) << 2u) >> 2u;
                    _50[_1190] = 4294967295u;
                    bool _1223 = ((((((_1148 <= _1149) && (!(isnan(_876) || isnan(_876)))) && (!(isnan(_879) || isnan(_879)))) && (!(isnan(_880) || isnan(_880)))) && (!(isnan(_1177) || isnan(_1177)))) && (!(isnan(_1178) || isnan(_1178)))) && (!(isnan(_1179) || isnan(_1179)));
                    bool _1234;
                    if (_1223)
                    {
                        RayDesc _7ident = {float3(_876, _879, _880), _1148, float3(_1177, _1178, _1179), _1149};
                        // Site 1 (console entry 0x6e0): structure view 0, flags RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH, mask 0x80.
                        _1226.TraceRayInline(_39, 5u, 128u, _7ident);
                        bool _1231;
                        do
                        {
                            _1231 = _1226.Proceed();
                        } while (_1231);
                        uint _1232 = _1226.CommittedStatus();
                        _1234 = _1232 == 1u;
                    }
                    else
                    {
                        _1234 = false;
                    }
                    uint _1235 = uint(_1234);
                    bool _1236 = 0u == _1235;
                    bool _1237 = !_1236;
                    uint _1283;
                    uint _1284;
                    uint _1285;
                    uint _1286;
                    if (_1122 ? (_1124 || _1237) : _1237)
                    {
                        _1283 = _866;
                        _1284 = _871;
                        _1285 = _878;
                        _1286 = _1235;
                    }
                    else
                    {
                        uint _1430;
                        uint _1432;
                        uint _1434;
                        uint _1436;
                        if (_1124)
                        {
                            _1430 = _866;
                            _1432 = _871;
                            _1434 = _878;
                            _1436 = _1235;
                        }
                        else
                        {
                            _50[_1190] = 4294967295u;
                            bool _1247;
                            if (_1223)
                            {
                                RayDesc _8ident = {float3(_876, _879, _880), _1148, float3(_1177, _1178, _1179), _1149};
                                // One of sites 2, 3 (not told apart: the same structure view 1, flags RAY_FLAG_FORCE_OPAQUE | RAY_FLAG_ACCEPT_FIRST_HIT_AND_END_SEARCH | RAY_FLAG_CULL_BACK_FACING_TRIANGLES, mask 0x40).
                                _1240.TraceRayInline(_40, 21u, 64u, _8ident);
                                bool _1244;
                                do
                                {
                                    _1244 = _1240.Proceed();
                                } while (_1244);
                                uint _1245 = _1240.CommittedStatus();
                                _1247 = _1245 == 1u;
                            }
                            else
                            {
                                _1247 = false;
                            }
                            uint _1248 = uint(_1247);
                            uint _1429;
                            uint _1431;
                            uint _1433;
                            if (!(0u != ((_453 && (_454 && (_1236 && (0u != _1248)))) ? ((_453 && (_454 && (_1236 && (4u > (4u & _1248))))) ? 1u : 2u) : 0u)))
                            {
                                _1429 = _866;
                                _1431 = _871;
                                _1433 = _878;
                            }
                            else
                            {
                                uint _1266 = (((uint(_877) << 16u) | _871) | _881) | 32768u;
                                heap_RWBuffer_float4(min(asuint(asfloat(table_lists.Load<uint>((_464 >> 2u) * 4 + 0))), 999999u))[_772] = asfloat(_1266).xxxx;
                                _1429 = _1266;
                                _1431 = _1266;
                                _1433 = _1266;
                            }
                            _1430 = _1429;
                            _1432 = _1431;
                            _1434 = _1433;
                            _1436 = 0u;
                        }
                        _1283 = _1430;
                        _1284 = _1432;
                        _1285 = _1434;
                        _1286 = _1436;
                    }
                    uint _1421;
                    uint _1424;
                    uint _1427;
                    bool _1440;
                    if (_1122 ? (_1124 || _1236) : _1236)
                    {
                        _1421 = _1420;
                        _1424 = _1420;
                        _1427 = _1420;
                        _1440 = false;
                    }
                    else
                    {
                        bool _1291 = _1236 ? false : (4u > (4u & _1286));
                        bool _1300 = _1236 ? false : (0u != _1286);
                        bool _1309 = !(0u != ((_453 && (_454 && (_1122 ? (_1124 ? false : _1300) : (_1124 ? (_1123 ? false : _1300) : _1300)))) ? ((_453 && (_454 && (_1122 ? (_1124 ? false : _1291) : (_1124 ? (_1123 ? false : _1291) : _1291)))) ? 1u : 2u) : 0u));
                        uint _1419;
                        uint _1423;
                        uint _1426;
                        bool _1439;
                        if (_1122 ? (_1124 || _1309) : _1309)
                        {
                            _1419 = _1420;
                            _1423 = _1420;
                            _1426 = _1420;
                            _1439 = false;
                        }
                        else
                        {
                            _1419 = _1283;
                            _1423 = _1284;
                            _1426 = _1285;
                            _1439 = true;
                        }
                        _1421 = _1419;
                        _1424 = _1423;
                        _1427 = _1426;
                        _1440 = _1439;
                    }
                    _1379 = _1421;
                    _1380 = _1424;
                    _1381 = _1427;
                    _1418 = _1440;
                }
                if (_1418)
                {
                    heap_RWBuffer_float4(min(asuint(asfloat(table_lists.Load<uint>((_464 >> 2u) * 4 + 0))), 999999u))[_772] = asfloat((((uint(asfloat(_1381)) << 16u) | _1380) | (65535u & _1379)) | 32768u).xxxx;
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
