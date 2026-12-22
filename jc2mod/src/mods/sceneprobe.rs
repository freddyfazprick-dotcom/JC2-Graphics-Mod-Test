//! Scene probe (F9 in JC2FX 4.44+): lists every render block the game has in memory, for the world-space path tracer,
//! and its Havok physics world (rigid bodies, collision shapes), for the PhysX effects.
//!
//! Every C++ object starts with a pointer to its class's vtable, and the disassembly gives the vtable address of every
//! render-block class. So one pass over the game's private memory finds them all, without knowing which list holds
//! them. For each it saves the object's first bytes and the memory its pointers lead to; matched offline against the
//! draw calls JC2FX captured in the same frame, that shows where the transform and the mesh buffers are stored.
//!
//! Read-only. Everything is read with ReadProcessMemory on ourselves, which fails cleanly when another thread frees the
//! memory meanwhile. Each vtable is checked against the class name in the game's own RTTI first, so a different build
//! finds nothing instead of nonsense. Objects the game has freed can still show up (their vtable pointer stays behind).
use core::ffi::c_void;
use std::io::Write;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Render-block and Havok physics classes of the Steam 2026-12 layout: (vtable, class name), sorted by address.
static CLASSES: &[(u32, &str)] = &[
    (0x00eb9dfc, "CRenderBlockSkidmarks"),
    (0x00eb9e84, "CRenderBlockFlag"),
    (0x00ebe7ec, "CCreatureRenderBlock"),
    (0x00f0d0c4, "CPhysicsGameObject"),
    (0x00f0dc3c, "CNavMeshShape"),
    (0x00f0ef7c, "CRenderBlockCirrusClouds"),
    (0x00f0f00c, "CRenderBlockClouds"),
    (0x00f0f094, "CRenderBlockFogGradient"),
    (0x00f0f11c, "CRenderBlockSkyGradient"),
    (0x00f0f1e4, "CRenderBlockSoftClouds"),
    (0x00f0f26c, "CRenderBlockWeather"),
    (0x00f0f334, "CStarsRenderBlock"),
    (0x00f1fb04, "CForestPatch"),
    (0x00f1feac, "CTerrainRenderBlock"),
    (0x00f20124, "CParticleRenderBlock"),
    (0x00f20be4, "CTerrainRenderBlockCommon"),
    (0x00f20c6c, "CTerrainRenderBlockForest"),
    (0x00f20cf4, "CTerrainRenderBlockForestFin"),
    (0x00f20e64, "CNvWaterHighEndRenderBlock"),
    (0x00f21094, "CWaterHighEndRenderBlock"),
    (0x00f21124, "CWaterWavesRenderBlock"),
    (0x00f21214, "CRenderBlockGrass"),
    (0x00f212a4, "CRenderBlockLeaves"),
    (0x00f2132c, "CTreeImpostorTopRB"),
    (0x00f213b4, "CTreeImpostorTrunkRB"),
    (0x00f215c4, "CWaterGodraysRenderBlock"),
    (0x00f22514, "CRenderBlockDecalDeformable"),
    (0x00f225dc, "CRenderBlockDecalSkinned"),
    (0x00f2282c, "CRenderBlockFactory"),
    (0x00f22c64, "CRenderBlockSplineRoad"),
    (0x00f22cec, "CRenderBlockTriangle"),
    (0x00f22db4, "CRenderBlockWindow"),
    (0x00f22e74, "CRenderBlockSkinnedGeneral"),
    (0x00f22f74, "CRenderBlock"),
    (0x00f234bc, "CRenderBlockDeformableWindow"),
    (0x00f23584, "CRenderBlock3DText"),
    (0x00f2360c, "CRenderBlockBark"),
    (0x00f23694, "CRenderBlockBeam"),
    (0x00f2371c, "CRenderBlockBillboardFoliage"),
    (0x00f237a4, "CRenderBlockBullet"),
    (0x00f2386c, "CRenderBlockCarPaint"),
    (0x00f23934, "CRenderBlockCarPaintSimple"),
    (0x00f239bc, "CRenderBlockDecalSimple"),
    (0x00f23a84, "CRenderBlockFacade"),
    (0x00f23b4c, "CRenderBlockFoliage"),
    (0x00f23bd4, "CRenderBlockFont"),
    (0x00f23c9c, "CRenderBlockGeneral"),
    (0x00f23d24, "CRenderBlockHalo"),
    (0x00f23dac, "CRenderBlockLambert"),
    (0x00f23e34, "CRenderBlockLights"),
    (0x00f23ebc, "CRenderBlockLine"),
    (0x00f23f44, "CRenderBlockOccluder"),
    (0x00f23fcc, "CRenderBlockOpen"),
    (0x00f24094, "CRenderBlockAOBox"),
    (0x00f2411c, "CRenderBlockBox"),
    (0x00f241a4, "CRenderBlock2DTex1"),
    (0x00f2422c, "CRenderBlock2DTex2"),
    (0x00f242b4, "CRenderBlockMerged"),
    (0x00f269fc, "CPhysicsSystem"),
    (0x00f27970, "CCustomSampledHeightFieldShape"),
    (0x00f28e8c, "CRenderBlockAnark"),
    (0x00faad2c, "hkpCapsuleShape"),
    (0x00faad8c, "hkpSphereShape"),
    (0x00faae9c, "hkpListShape"),
    (0x00faaf3c, "hkpCylinderShape"),
    (0x00faafc8, "hkpMorphExtendedMeshShape"),
    (0x00faaffc, "hkpTriangleShape"),
    (0x00fab08c, "hkpConvexTransformShape"),
    (0x00fab398, "hkpMoppBvTreeShape"),
    (0x00fab558, "hkpSimpleMeshShape"),
    (0x00fab644, "hkpMultiRayShape"),
    (0x00faba44, "hkpConvexVerticesShape"),
    (0x00fabd6c, "hkpTriSampledHeightFieldBvTreeShape"),
    (0x00fabdec, "hkpTransformShape"),
    (0x00fabe44, "hkpSampledHeightFieldShape"),
    (0x00fabe7c, "hkpStorageSampledHeightFieldShape"),
    (0x00fac294, "hkpPlaneShape"),
    (0x00fac33c, "hkpMultiSphereShape"),
    (0x00fac444, "hkpFastMeshShape"),
    (0x00fac5ec, "hkpConvexTranslateShape"),
    (0x00fac6e8, "hkpConvexPieceMeshShape"),
    (0x00fac7b4, "hkpConvexListShape"),
    (0x00fac8e4, "hkpBvShape"),
    (0x00fac924, "hkpBoxShape"),
    (0x00fad84c, "hkpExtendedMeshShape"),
    (0x00fad9e4, "hkpMeshShape"),
    (0x00fada6c, "hkpStorageMorphExtendedMeshShape"),
    (0x00fadad4, "hkpStorageMeshShape"),
    (0x00fadb44, "hkpStorageExtendedMeshShape"),
    (0x00fae0e4, "hkpConvexPieceShape"),
    (0x00fae6b8, "hkpWorld"),
    (0x00faec58, "hkpRigidBody"),
    (0x00fb2520, "hkpSimulationIsland"),
];
const OBJ_BYTES: usize = 640;       // a Havok rigid body is over 500 bytes
const PTR_BYTES: usize = 96;
const MAX_OBJ: usize = 80_000;
const MAX_PTR: usize = 200_000;
const CHUNK: usize = 1 << 20;

/// Reads our own memory; false (never a crash) if any of it is gone.
pub fn peek(addr: usize, out: &mut [u8]) -> bool {
    let mut got = 0usize;
    addr >= 0x10000 && unsafe { ReadProcessMemory(GetCurrentProcess(), addr as *const c_void, out.as_mut_ptr() as *mut c_void, out.len(), &mut got) } != 0 && got == out.len()
}
fn peek_u32(addr: usize) -> Option<u32> { let mut b = [0u8; 4]; peek(addr, &mut b).then(|| u32::from_le_bytes(b)) }

/// MSVC RTTI: vtable[-1] -> complete object locator, +0x0c -> type descriptor, +8 = ".?AVClass@Namespace@@".
fn rtti_ok(vtable: u32, name: &str) -> bool {
    let Some(col) = peek_u32(vtable as usize - 4) else { return false };
    let Some(td) = peek_u32(col as usize + 12) else { return false };
    let mut b = [0u8; 96];
    peek(td as usize + 8, &mut b) && b.starts_with(format!(".?AV{name}@").as_bytes())
}

fn scan(classes: &[(u32, &str)]) -> (Vec<(u32, u32)>, u64) {
    let (Some(lo), Some(hi)) = (classes.first().map(|c| c.0), classes.last().map(|c| c.0)) else { return (Vec::new(), 0) };
    let mut buf = vec![0u8; CHUNK];
    let own = buf.as_ptr() as usize..buf.as_ptr() as usize + CHUNK;     // the copy itself must not be scanned
    let (mut hits, mut bytes, mut a) = (Vec::new(), 0u64, 0x10000usize);
    while hits.len() < MAX_OBJ {
        let mut mb: MEMORY_BASIC_INFORMATION = unsafe { core::mem::zeroed() };
        if unsafe { VirtualQuery(a as *const c_void, &mut mb, core::mem::size_of_val(&mb)) } == 0 { break; }
        let (base, size) = (mb.BaseAddress as usize, mb.RegionSize);
        let Some(end) = base.checked_add(size) else { break };
        // committed, private (heaps, not DLLs or mapped files), plain read/write
        if mb.State == 0x1000 && mb.Type == 0x20000 && mb.Protect == 0x04 {
            let mut p = base;
            while p < end {
                let n = CHUNK.min(end - p);
                if peek(p, &mut buf[..n]) {
                    bytes += n as u64;
                    for (i, w) in buf[..n].chunks_exact(4).enumerate() {
                        let v = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
                        if v < lo || v > hi { continue; }
                        let at = p + i * 4;
                        if own.contains(&at) { continue; }
                        if let Ok(c) = classes.binary_search_by_key(&v, |c| c.0) { if hits.len() < MAX_OBJ { hits.push((c as u32, at as u32)); } }
                    }
                }
                p += n;
            }
        }
        a = end;
    }
    (hits, bytes)
}

fn run(index: u32) -> std::io::Result<u32> {
    let t0 = std::time::Instant::now();
    let classes: Vec<(u32, &str)> = CLASSES.iter().copied().filter(|c| rtti_ok(c.0, c.1)).collect();
    if classes.is_empty() { crate::log!("SceneProbe: none of the classes are where this build's map says - nothing scanned"); return Ok(0); }
    let (hits, bytes) = scan(&classes);
    let mut objs = Vec::with_capacity(hits.len());
    let mut ptrs = std::collections::BTreeSet::new();
    for &(c, a) in &hits {
        let mut b = [0u8; OBJ_BYTES];
        if !peek(a as usize, &mut b) { continue; }
        for w in b.chunks_exact(4).skip(1) {
            let v = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
            // heap-looking, aligned, outside the exe's own image
            if v & 3 == 0 && v >= 0x0140_0000 && v < 0xfff0_0000 && ptrs.len() < MAX_PTR { ptrs.insert(v); }
        }
        objs.push((c, a, b));
    }
    let path = crate::module_dir().join(format!("JC2Mod_scene_{index:03}.bin"));
    let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
    let mut kept = Vec::with_capacity(ptrs.len());
    for p in ptrs { let mut b = [0u8; PTR_BYTES]; if peek(p as usize, &mut b) { kept.push((p, b)); } }
    for v in [0x4252_434au32 /* "JCRB" */, 1, classes.len() as u32, objs.len() as u32, kept.len() as u32, OBJ_BYTES as u32, PTR_BYTES as u32, 0] { f.write_all(&v.to_le_bytes())?; }
    for (v, n) in &classes { let mut b = [0u8; 48]; b[..n.len()].copy_from_slice(n.as_bytes()); f.write_all(&v.to_le_bytes())?; f.write_all(&b)?; }
    for (c, a, b) in &objs { f.write_all(&c.to_le_bytes())?; f.write_all(&a.to_le_bytes())?; f.write_all(b)?; }
    for (p, b) in &kept { f.write_all(&p.to_le_bytes())?; f.write_all(b)?; }
    f.flush()?;
    let mut n = vec![0u32; classes.len()];
    for o in &objs { n[o.0 as usize] += 1; }
    let mut by: Vec<(u32, &str)> = n.iter().zip(&classes).filter(|x| *x.0 > 0).map(|x| (*x.0, x.1 .1)).collect();
    by.sort_by(|a, b| b.0.cmp(&a.0));
    crate::log!("SceneProbe {index:03}: {} objects of {} classes ({} of {} classes verified), {} linked memory pieces; {:.0} MB scanned in {:.2} s -> {}",
                objs.len(), by.len(), classes.len(), CLASSES.len(), kept.len(), bytes as f64 / 1048576.0, t0.elapsed().as_secs_f32(), path.display());
    crate::log!("SceneProbe {index:03}: {}", by.iter().map(|(n, c)| format!("{c} {n}")).collect::<Vec<_>>().join(", "));
    Ok(objs.len() as u32)
}

/// For JC2FX's F9 probe, once per key press: writes JC2Mod_scene_NNN.bin, returns the number of render blocks found.
#[no_mangle]
pub extern "C" fn jc2mod_scene_probe(index: u32) -> u32 {
    if crate::safemode::is_safe() { return 0; }
    match run(index) { Ok(n) => n, Err(e) => { crate::log!("SceneProbe: could not write the file: {e}"); 0 } }
}

/// Calls `f(address, bytes)` for every piece of the game's private read/write memory; pieces overlap by `overlap`
/// bytes, so an object of that size is always whole in one of them (and can be seen twice).
pub fn each_private_block(overlap: usize, mut f: impl FnMut(usize, &[u8])) {
    let mut buf = vec![0u8; CHUNK + overlap];
    let own = buf.as_ptr() as usize..buf.as_ptr() as usize + buf.len();
    let mut a = 0x10000usize;
    loop {
        let mut mb: MEMORY_BASIC_INFORMATION = unsafe { core::mem::zeroed() };
        if unsafe { VirtualQuery(a as *const c_void, &mut mb, core::mem::size_of_val(&mb)) } == 0 { break; }
        let (base, size) = (mb.BaseAddress as usize, mb.RegionSize);
        let Some(end) = base.checked_add(size) else { break };
        if mb.State == 0x1000 && mb.Type == 0x20000 && mb.Protect == 0x04 {
            let mut p = base;
            while p < end {
                let n = (CHUNK + overlap).min(end - p);
                if !own.contains(&p) && !(p..p + n).contains(&own.start) && peek(p, &mut buf[..n]) { f(p, &buf[..n]); }
                p += CHUNK;
            }
        }
        a = end;
    }
}
