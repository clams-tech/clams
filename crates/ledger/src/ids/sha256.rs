#![doc = "Minimal pure-Rust SHA-256 digest used for deterministic compact posting identifiers."]

const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const INITIAL_STATE: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

pub(super) fn digest_16(parts: &[&[u8]]) -> [u8; 16] {
    let mut state = INITIAL_STATE;
    let mut block = [0_u8; 64];
    let mut buffered = 0_usize;
    let mut total_bits = 0_u64;
    for part in parts {
        for &byte in *part {
            if let Some(slot) = block.get_mut(buffered) {
                *slot = byte;
            }
            buffered = buffered.saturating_add(1);
            total_bits = total_bits.wrapping_add(8);
            if buffered == 64 {
                compress(&mut state, &block);
                buffered = 0;
            }
        }
    }
    if let Some(slot) = block.get_mut(buffered) {
        *slot = 0x80;
    }
    buffered = buffered.saturating_add(1);
    if buffered > 56 {
        if let Some(tail) = block.get_mut(buffered..) {
            tail.fill(0);
        }
        compress(&mut state, &block);
        buffered = 0;
    }
    if let Some(pad) = block.get_mut(buffered..56) {
        pad.fill(0);
    }
    if let Some(len_bytes) = block.get_mut(56..64) {
        len_bytes.copy_from_slice(&total_bits.to_be_bytes());
    }
    compress(&mut state, &block);
    let mut out = [0_u8; 16];
    let (out_chunks, _) = out.as_chunks_mut::<4>();
    for (chunk, word) in out_chunks.iter_mut().zip(state) {
        *chunk = word.to_be_bytes();
    }
    out
}

fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut schedule = [0_u32; 64];
    let (block_chunks, _) = block.as_chunks::<4>();
    for (slot, chunk) in schedule.iter_mut().take(16).zip(block_chunks) {
        *slot = u32::from_be_bytes(*chunk);
    }
    for idx in 16_usize..64 {
        let w15 = schedule.get(idx.saturating_sub(15)).copied().unwrap_or(0);
        let w2 = schedule.get(idx.saturating_sub(2)).copied().unwrap_or(0);
        let w16 = schedule.get(idx.saturating_sub(16)).copied().unwrap_or(0);
        let w7 = schedule.get(idx.saturating_sub(7)).copied().unwrap_or(0);
        let sig0 = w15.rotate_right(7) ^ w15.rotate_right(18) ^ (w15 >> 3);
        let sig1 = w2.rotate_right(17) ^ w2.rotate_right(19) ^ (w2 >> 10);
        if let Some(slot) = schedule.get_mut(idx) {
            *slot = w16.wrapping_add(sig0).wrapping_add(w7).wrapping_add(sig1);
        }
    }
    let [
        mut r0,
        mut r1,
        mut r2,
        mut r3,
        mut r4,
        mut r5,
        mut r6,
        mut r7,
    ] = *state;
    for (round_key, word) in K.into_iter().zip(schedule) {
        let s1 = r4.rotate_right(6) ^ r4.rotate_right(11) ^ r4.rotate_right(25);
        let ch = (r4 & r5) ^ ((!r4) & r6);
        let temp1 = r7
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(round_key)
            .wrapping_add(word);
        let s0 = r0.rotate_right(2) ^ r0.rotate_right(13) ^ r0.rotate_right(22);
        let maj = (r0 & r1) ^ (r0 & r2) ^ (r1 & r2);
        let temp2 = s0.wrapping_add(maj);
        r7 = r6;
        r6 = r5;
        r5 = r4;
        r4 = r3.wrapping_add(temp1);
        r3 = r2;
        r2 = r1;
        r1 = r0;
        r0 = temp1.wrapping_add(temp2);
    }
    let deltas = [r0, r1, r2, r3, r4, r5, r6, r7];
    for (slot, delta) in state.iter_mut().zip(deltas) {
        *slot = slot.wrapping_add(delta);
    }
}
