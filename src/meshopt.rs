//! Codecs for the glTF `EXT_meshopt_compression` extension: the attribute (vertex)
//! codec, version 0, and the index sequence codec. Written from the format description
//! in the extension specification; three.js, Babylon.js and gltfpack decode the output.
//!
//! Both codecs only reorder and delta-pack bytes, so they are lossless.

const BLOCK_BYTES: usize = 8192;
const BLOCK_MAX: usize = 256;
const GROUP: usize = 16;
const TAIL_MAX: usize = 32;

fn block_size(vs: usize) -> usize {
    ((BLOCK_BYTES / vs) & !(GROUP - 1)).min(BLOCK_MAX)
}

fn zigzag8(v: u8) -> u8 {
    ((v as i8 >> 7) as u8) ^ (v << 1)
}

fn unzigzag8(v: u8) -> u8 {
    0u8.wrapping_sub(v & 1) ^ (v >> 1)
}

fn measure(g: &[u8], bits: usize) -> usize {
    match bits {
        0 => {
            if g.iter().all(|&b| b == 0) {
                0
            } else {
                usize::MAX
            }
        }
        8 => GROUP,
        _ => {
            let sentinel = (1u8 << bits) - 1;
            GROUP * bits / 8 + g.iter().filter(|&&b| b >= sentinel).count()
        }
    }
}

fn encode_group(out: &mut Vec<u8>, g: &[u8], bits: usize) {
    match bits {
        0 => {}
        8 => out.extend_from_slice(g),
        _ => {
            let sentinel = (1u8 << bits) - 1;
            let per = 8 / bits;
            let mut extra = Vec::new();
            for chunk in g.chunks(per) {
                let mut byte = 0u8;
                for &v in chunk {
                    let enc = if v >= sentinel {
                        extra.push(v);
                        sentinel
                    } else {
                        v
                    };
                    byte = (byte << bits) | enc;
                }
                out.push(byte);
            }
            out.extend_from_slice(&extra);
        }
    }
}

fn encode_bytes(out: &mut Vec<u8>, buf: &[u8]) {
    debug_assert!(buf.len() % GROUP == 0);
    let groups = buf.len() / GROUP;
    let hstart = out.len();
    out.resize(hstart + (groups + 3) / 4, 0);
    for gi in 0..groups {
        let g = &buf[gi * GROUP..gi * GROUP + GROUP];
        let (mut best, mut best_size) = (3usize, GROUP);
        for (log, bits) in [(0usize, 0usize), (1, 2), (2, 4)] {
            let s = measure(g, bits);
            if s < best_size {
                best = log;
                best_size = s;
            }
        }
        out[hstart + gi / 4] |= (best as u8) << ((gi % 4) * 2);
        encode_group(out, g, [0, 2, 4, 8][best]);
    }
}

/// Encode `count` vertices of `vs` bytes each (`vs` a multiple of 4, at most 256).
pub fn encode_vertices(data: &[u8], count: usize, vs: usize) -> Vec<u8> {
    assert!(vs % 4 == 0 && vs <= 256 && data.len() >= count * vs);
    let mut out = vec![0xA0u8];
    let first: Vec<u8> = if count > 0 { data[..vs].to_vec() } else { vec![0; vs] };
    let mut last = first.clone();
    let bs = block_size(vs);
    let mut buf = vec![0u8; BLOCK_MAX];
    let mut off = 0;
    while off < count {
        let n = bs.min(count - off);
        let aligned = (n + GROUP - 1) & !(GROUP - 1);
        for k in 0..vs {
            buf[..aligned].iter_mut().for_each(|b| *b = 0);
            let mut p = last[k];
            for i in 0..n {
                let v = data[(off + i) * vs + k];
                buf[i] = zigzag8(v.wrapping_sub(p));
                p = v;
            }
            encode_bytes(&mut out, &buf[..aligned]);
        }
        last.copy_from_slice(&data[(off + n - 1) * vs..(off + n) * vs]);
        off += n;
    }
    if vs < TAIL_MAX {
        out.resize(out.len() + TAIL_MAX - vs, 0);
    }
    out.extend_from_slice(&first);
    out
}

fn decode_group(data: &[u8], pos: &mut usize, out: &mut [u8], log: u8) -> Result<(), String> {
    let need = |n: usize, pos: usize| if pos + n > data.len() { Err("meshopt: truncated data".to_string()) } else { Ok(()) };
    match log {
        0 => out.iter_mut().for_each(|b| *b = 0),
        3 => {
            need(GROUP, *pos)?;
            out.copy_from_slice(&data[*pos..*pos + GROUP]);
            *pos += GROUP;
        }
        _ => {
            let bits = if log == 1 { 2 } else { 4 };
            let sentinel = (1u8 << bits) - 1;
            let packed = GROUP * bits / 8;
            need(packed, *pos)?;
            let mut extra = *pos + packed;
            let per = 8 / bits;
            for i in 0..GROUP {
                let byte = data[*pos + i / per];
                let shift = 8 - bits * (i % per + 1);
                let enc = (byte >> shift) & sentinel;
                out[i] = if enc == sentinel {
                    need(1, extra)?;
                    extra += 1;
                    data[extra - 1]
                } else {
                    enc
                };
            }
            *pos = extra;
        }
    }
    Ok(())
}

/// Decode what [`encode_vertices`] wrote.
pub fn decode_vertices(data: &[u8], count: usize, vs: usize) -> Result<Vec<u8>, String> {
    let tail = vs.max(TAIL_MAX);
    if data.len() < 1 + tail || data[0] != 0xA0 {
        return Err("meshopt: not a version 0 vertex stream".into());
    }
    let mut last = data[data.len() - vs..].to_vec();
    let mut out = vec![0u8; count * vs];
    let bs = block_size(vs);
    let mut pos = 1;
    let mut buf = vec![0u8; BLOCK_MAX];
    let mut off = 0;
    while off < count {
        let n = bs.min(count - off);
        let aligned = (n + GROUP - 1) & !(GROUP - 1);
        for k in 0..vs {
            let groups = aligned / GROUP;
            let h = pos;
            pos += (groups + 3) / 4;
            for gi in 0..groups {
                if h + gi / 4 >= data.len() {
                    return Err("meshopt: truncated data".into());
                }
                let log = (data[h + gi / 4] >> ((gi % 4) * 2)) & 3;
                decode_group(data, &mut pos, &mut buf[gi * GROUP..gi * GROUP + GROUP], log)?;
            }
            let mut p = last[k];
            for i in 0..n {
                let v = unzigzag8(buf[i]).wrapping_add(p);
                out[(off + i) * vs + k] = v;
                p = v;
            }
        }
        last.copy_from_slice(&out[(off + n - 1) * vs..(off + n) * vs]);
        off += n;
    }
    if data.len() - pos != tail {
        return Err("meshopt: vertex stream has the wrong length".into());
    }
    Ok(out)
}

fn vbyte(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 127) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 128);
    }
}

/// Encode an index list with the index sequence codec (mode `INDICES`).
pub fn encode_indices(idx: &[u32]) -> Vec<u8> {
    let mut out = vec![0xD1u8];
    let mut last = [0u32; 2];
    for &i in idx {
        let d0 = i.wrapping_sub(last[0]) as i32;
        let d1 = i.wrapping_sub(last[1]) as i32;
        let cur = (d1.unsigned_abs() < d0.unsigned_abs()) as usize;
        let d = if cur == 1 { d1 } else { d0 };
        let zz = ((d << 1) ^ (d >> 31)) as u32;
        vbyte(&mut out, (zz << 1) | cur as u32);
        last[cur] = i;
    }
    out.extend_from_slice(&[0; 4]);
    out
}

/// Decode what [`encode_indices`] wrote.
pub fn decode_indices(data: &[u8], count: usize) -> Result<Vec<u32>, String> {
    if data.len() < 1 + count + 4 || data[0] & 0xF0 != 0xD0 {
        return Err("meshopt: not an index sequence".into());
    }
    let end = data.len() - 4;
    let mut pos = 1;
    let mut last = [0u32; 2];
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut v = 0u32;
        let mut shift = 0;
        loop {
            if pos >= end {
                return Err("meshopt: truncated index data".into());
            }
            let b = data[pos];
            pos += 1;
            v |= ((b & 127) as u32) << shift;
            shift += 7;
            if b < 128 || shift > 28 {
                break;
            }
        }
        let cur = (v & 1) as usize;
        let v = v >> 1;
        let d = (v >> 1) ^ 0u32.wrapping_sub(v & 1);
        let i = last[cur].wrapping_add(d);
        last[cur] = i;
        out.push(i);
    }
    if pos != end {
        return Err("meshopt: index data has the wrong length".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_round_trip() {
        for &(n, vs) in &[(0usize, 4usize), (1, 8), (17, 4), (300, 8), (1000, 20), (77, 64)] {
            let mut s = 12345u32;
            let data: Vec<u8> = (0..n * vs)
                .map(|i| {
                    s = s.wrapping_mul(1103515245).wrapping_add(12345);
                    if i % 3 == 0 { (i / vs) as u8 } else { (s >> 16) as u8 & if i % 2 == 0 { 3 } else { 255 } }
                })
                .collect();
            let enc = encode_vertices(&data, n, vs);
            assert_eq!(decode_vertices(&enc, n, vs).unwrap(), data, "n={n} vs={vs}");
        }
    }

    #[test]
    fn index_round_trip() {
        let idx: Vec<u32> = (0..3000u32).map(|i| (i * 7919) % 2000 + if i % 5 == 0 { 70000 } else { 0 }).collect();
        let enc = encode_indices(&idx);
        assert_eq!(decode_indices(&enc, idx.len()).unwrap(), idx);
    }
}
