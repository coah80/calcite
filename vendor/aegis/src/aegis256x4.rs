use core::fmt;

use super::{AesBlock, AesBlock4};
pub use crate::Error;

pub type Key = [u8; 32];

pub type Nonce = [u8; 32];

pub type Tag<const TAG_BYTES: usize> = [u8; TAG_BYTES];

#[derive(Clone, Copy)]
struct State {
    s0: AesBlock4,
    s1: AesBlock4,
    s2: AesBlock4,
    s3: AesBlock4,
    s4: AesBlock4,
    s5: AesBlock4,
}

impl State {
    #[inline(always)]
    fn update(&mut self, m: AesBlock4) {
        let tmp = self.s5;
        self.s5 = self.s4.round(self.s5);
        self.s4 = self.s3.round(self.s4);
        self.s3 = self.s2.round(self.s3);
        self.s2 = self.s1.round(self.s2);
        self.s1 = self.s0.round(self.s1);
        self.s0 = tmp.round(self.s0).xor(m);
    }

    #[inline(always)]
    fn new(key: &Key, nonce: &Nonce) -> Self {
        let c0 = AesBlock::from_bytes(&[
            0x00, 0x01, 0x01, 0x02, 0x03, 0x05, 0x08, 0x0d, 0x15, 0x22, 0x37, 0x59, 0x90, 0xe9,
            0x79, 0x62,
        ]);
        let c1 = AesBlock::from_bytes(&[
            0xdb, 0x3d, 0x18, 0x55, 0x6d, 0xc2, 0x2f, 0xf1, 0x20, 0x11, 0x31, 0x42, 0x73, 0xb5,
            0x28, 0xdd,
        ]);

        let k0 = AesBlock::from_bytes(&key[0..16]);
        let k1 = AesBlock::from_bytes(&key[16..32]);
        let n0 = AesBlock::from_bytes(&nonce[0..16]);
        let n1 = AesBlock::from_bytes(&nonce[16..32]);
        let k0n0 = k0.xor(n0);
        let k1n1 = k1.xor(n1);
        let k0c0 = k0.xor(c0);
        let k1c1 = k1.xor(c1);

        let ctx0 = AesBlock::from_bytes(&[0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let ctx1 = AesBlock::from_bytes(&[1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let ctx2 = AesBlock::from_bytes(&[2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let ctx3 = AesBlock::from_bytes(&[3, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

        let k0n0_4 = AesBlock4::from_blocks(k0n0, k0n0, k0n0, k0n0);
        let k1n1_4 = AesBlock4::from_blocks(k1n1, k1n1, k1n1, k1n1);
        let c0_4 = AesBlock4::from_blocks(c0, c0, c0, c0);
        let c1_4 = AesBlock4::from_blocks(c1, c1, c1, c1);
        let k0c0_4 = AesBlock4::from_blocks(k0c0, k0c0, k0c0, k0c0);
        let k1c1_4 = AesBlock4::from_blocks(k1c1, k1c1, k1c1, k1c1);
        let ctx = AesBlock4::from_blocks(ctx0, ctx1, ctx2, ctx3);
        let k0_4 = AesBlock4::from_blocks(k0, k0, k0, k0);
        let k1_4 = AesBlock4::from_blocks(k1, k1, k1, k1);

        let mut state = State {
            s0: k0n0_4,
            s1: k1n1_4,
            s2: c1_4,
            s3: c0_4,
            s4: k0c0_4,
            s5: k1c1_4,
        };

        for _ in 0..4 {
            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k0_4);

            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k1_4);

            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k0n0_4);

            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k1n1_4);
        }

        state
    }

    #[inline(always)]
    fn absorb(&mut self, src: &[u8; 64]) {
        let m = AesBlock4::from_blocks(
            AesBlock::from_bytes(&src[0..16]),
            AesBlock::from_bytes(&src[16..32]),
            AesBlock::from_bytes(&src[32..48]),
            AesBlock::from_bytes(&src[48..64]),
        );
        self.update(m);
    }

    #[inline(always)]
    fn xor_keystream(&mut self, mc: &mut [u8]) {
        let mut z = [0u8; 64];
        self.enc(&mut z, &[0u8; 64]);
        for (byte, z) in mc.iter_mut().zip(z) {
            *byte ^= z;
        }
    }

    fn stream(&mut self, out: &mut [u8]) {
        let (blocks, last) = out.as_chunks_mut::<64>();
        for block in blocks {
            self.enc(block, &[0u8; 64]);
        }
        last.fill(0);
        self.xor_keystream(last);
    }

    fn stream_xor(&mut self, mc: &mut [u8]) {
        let (blocks, last) = mc.as_chunks_mut::<64>();
        for block in blocks {
            self.xor_keystream(block);
        }
        self.xor_keystream(last);
    }

    fn absorb_ad(&mut self, ad: &[u8]) {
        let mut src = [0u8; 64];
        let mut i = 0;
        while i + 64 <= ad.len() {
            src.copy_from_slice(&ad[i..][..64]);
            self.absorb(&src);
            i += 64;
        }
        if !ad.len().is_multiple_of(64) {
            src.fill(0);
            src[..ad.len() % 64].copy_from_slice(&ad[i..]);
            self.absorb(&src);
        }
    }

    #[inline(always)]
    fn keystream(&self) -> AesBlock4 {
        self.s1.xor(self.s4).xor(self.s5).xor(self.s2.and(self.s3))
    }

    #[inline(always)]
    fn enc(&mut self, dst: &mut [u8; 64], src: &[u8; 64]) {
        let z = self.keystream();

        let m = AesBlock4::from_blocks(
            AesBlock::from_bytes(&src[0..16]),
            AesBlock::from_bytes(&src[16..32]),
            AesBlock::from_bytes(&src[32..48]),
            AesBlock::from_bytes(&src[48..64]),
        );

        let c = m.xor(z);
        let (c0, c1, c2, c3) = c.as_blocks();
        dst[0..16].copy_from_slice(&c0.to_bytes());
        dst[16..32].copy_from_slice(&c1.to_bytes());
        dst[32..48].copy_from_slice(&c2.to_bytes());
        dst[48..64].copy_from_slice(&c3.to_bytes());

        self.update(m);
    }

    #[inline(always)]
    fn dec(&mut self, dst: &mut [u8; 64], src: &[u8; 64]) {
        let z = self.keystream();

        let c = AesBlock4::from_blocks(
            AesBlock::from_bytes(&src[0..16]),
            AesBlock::from_bytes(&src[16..32]),
            AesBlock::from_bytes(&src[32..48]),
            AesBlock::from_bytes(&src[48..64]),
        );

        let m = c.xor(z);
        let (m0, m1, m2, m3) = m.as_blocks();
        dst[0..16].copy_from_slice(&m0.to_bytes());
        dst[16..32].copy_from_slice(&m1.to_bytes());
        dst[32..48].copy_from_slice(&m2.to_bytes());
        dst[48..64].copy_from_slice(&m3.to_bytes());

        self.update(m);
    }

    #[inline(always)]
    fn dec_partial(&mut self, dst: &mut [u8], src: &[u8]) {
        let len = src.len();
        debug_assert!(len < 64);

        let z = self.keystream();
        let (z0, z1, z2, z3) = z.as_blocks();

        let mut pad = [0u8; 64];
        pad[..len].copy_from_slice(src);

        let mut out = [0u8; 64];
        let p0 = AesBlock::from_bytes(&pad[0..16]).xor(z0);
        let p1 = AesBlock::from_bytes(&pad[16..32]).xor(z1);
        let p2 = AesBlock::from_bytes(&pad[32..48]).xor(z2);
        let p3 = AesBlock::from_bytes(&pad[48..64]).xor(z3);
        out[0..16].copy_from_slice(&p0.to_bytes());
        out[16..32].copy_from_slice(&p1.to_bytes());
        out[32..48].copy_from_slice(&p2.to_bytes());
        out[48..64].copy_from_slice(&p3.to_bytes());

        dst[..len].copy_from_slice(&out[..len]);

        let mut msg_pad = [0u8; 64];
        msg_pad[..len].copy_from_slice(&out[..len]);
        let m = AesBlock4::from_blocks(
            AesBlock::from_bytes(&msg_pad[0..16]),
            AesBlock::from_bytes(&msg_pad[16..32]),
            AesBlock::from_bytes(&msg_pad[32..48]),
            AesBlock::from_bytes(&msg_pad[48..64]),
        );
        self.update(m);
    }

    #[inline(always)]
    fn mac<const TAG_BYTES: usize>(&mut self, adlen: u64, mlen: u64) -> Tag<TAG_BYTES> {
        let mut sizes = [0u8; 16];
        sizes[..8].copy_from_slice(&(adlen * 8).to_le_bytes());
        sizes[8..16].copy_from_slice(&(mlen * 8).to_le_bytes());
        let u = AesBlock::from_bytes(&sizes);

        let (s30, s31, s32, s33) = self.s3.as_blocks();
        let t0 = s30.xor(u);
        let t1 = s31.xor(u);
        let t2 = s32.xor(u);
        let t3 = s33.xor(u);
        let t = AesBlock4::from_blocks(t0, t1, t2, t3);

        for _ in 0..7 {
            self.update(t);
        }

        let (s00, s01, s02, s03) = self.s0.as_blocks();
        let (s10, s11, s12, s13) = self.s1.as_blocks();
        let (s20, s21, s22, s23) = self.s2.as_blocks();
        let (s30, s31, s32, s33) = self.s3.as_blocks();
        let (s40, s41, s42, s43) = self.s4.as_blocks();
        let (s50, s51, s52, s53) = self.s5.as_blocks();

        let mut tag = [0u8; TAG_BYTES];
        if TAG_BYTES == 16 {
            let t0 = s00.xor(s10).xor(s20).xor(s30).xor(s40).xor(s50);
            let t1 = s01.xor(s11).xor(s21).xor(s31).xor(s41).xor(s51);
            let t2 = s02.xor(s12).xor(s22).xor(s32).xor(s42).xor(s52);
            let t3 = s03.xor(s13).xor(s23).xor(s33).xor(s43).xor(s53);
            tag.copy_from_slice(&t0.xor(t1).xor(t2).xor(t3).to_bytes()[..TAG_BYTES]);
        } else {
            let t0_lo = s00.xor(s10).xor(s20);
            let t1_lo = s01.xor(s11).xor(s21);
            let t2_lo = s02.xor(s12).xor(s22);
            let t3_lo = s03.xor(s13).xor(s23);
            let t0_hi = s30.xor(s40).xor(s50);
            let t1_hi = s31.xor(s41).xor(s51);
            let t2_hi = s32.xor(s42).xor(s52);
            let t3_hi = s33.xor(s43).xor(s53);
            tag[..16].copy_from_slice(&t0_lo.xor(t1_lo).xor(t2_lo).xor(t3_lo).to_bytes());
            tag[16..].copy_from_slice(&t0_hi.xor(t1_hi).xor(t2_hi).xor(t3_hi).to_bytes());
        }
        tag
    }
}

#[derive(Clone, Copy)]
pub struct Aegis256X4<const TAG_BYTES: usize> {
    state: State,
}

impl<const TAG_BYTES: usize> Aegis256X4<TAG_BYTES> {
    pub fn new(key: &Key, nonce: &Nonce) -> Self {
        debug_assert!(TAG_BYTES == 16 || TAG_BYTES == 32);
        Aegis256X4 {
            state: State::new(key, nonce),
        }
    }

    #[cfg(feature = "std")]
    pub fn encrypt(mut self, m: &[u8], ad: &[u8]) -> (Vec<u8>, Tag<TAG_BYTES>) {
        let state = &mut self.state;
        let mlen = m.len();
        let adlen = ad.len();
        let mut c = vec![0u8; mlen];

        state.absorb_ad(ad);

        let mut i = 0;
        while i + 64 <= mlen {
            let mut src = [0u8; 64];
            let mut dst = [0u8; 64];
            src.copy_from_slice(&m[i..i + 64]);
            state.enc(&mut dst, &src);
            c[i..i + 64].copy_from_slice(&dst);
            i += 64;
        }
        if !mlen.is_multiple_of(64) {
            let mut src = [0u8; 64];
            let mut dst = [0u8; 64];
            src[..mlen - i].copy_from_slice(&m[i..]);
            state.enc(&mut dst, &src);
            c[i..].copy_from_slice(&dst[..mlen - i]);
        }

        let tag = state.mac::<TAG_BYTES>(adlen as u64, mlen as u64);
        (c, tag)
    }

    pub fn encrypt_in_place(mut self, mc: &mut [u8], ad: &[u8]) -> Tag<TAG_BYTES> {
        let state = &mut self.state;
        let mclen = mc.len();
        let adlen = ad.len();

        state.absorb_ad(ad);

        let mut i = 0;
        while i + 64 <= mclen {
            let mut src = [0u8; 64];
            let mut dst = [0u8; 64];
            src.copy_from_slice(&mc[i..i + 64]);
            state.enc(&mut dst, &src);
            mc[i..i + 64].copy_from_slice(&dst);
            i += 64;
        }
        if !mclen.is_multiple_of(64) {
            let mut src = [0u8; 64];
            let mut dst = [0u8; 64];
            src[..mclen - i].copy_from_slice(&mc[i..]);
            state.enc(&mut dst, &src);
            mc[i..].copy_from_slice(&dst[..mclen - i]);
        }

        state.mac::<TAG_BYTES>(adlen as u64, mclen as u64)
    }

    #[cfg(feature = "std")]
    pub fn decrypt(mut self, c: &[u8], tag: &Tag<TAG_BYTES>, ad: &[u8]) -> Result<Vec<u8>, Error> {
        let state = &mut self.state;
        let clen = c.len();
        let adlen = ad.len();
        let mut m = vec![0u8; clen];

        state.absorb_ad(ad);

        let mut i = 0;
        while i + 64 <= clen {
            let mut src = [0u8; 64];
            let mut dst = [0u8; 64];
            src.copy_from_slice(&c[i..i + 64]);
            state.dec(&mut dst, &src);
            m[i..i + 64].copy_from_slice(&dst);
            i += 64;
        }
        if !clen.is_multiple_of(64) {
            state.dec_partial(&mut m[i..], &c[i..]);
        }

        let tag2 = state.mac::<TAG_BYTES>(adlen as u64, clen as u64);
        let mut acc = 0u8;
        for (a, b) in tag.iter().zip(tag2.iter()) {
            acc |= a ^ b;
        }
        if acc != 0 {
            m.fill(0xaa);
            return Err(Error::InvalidTag);
        }
        Ok(m)
    }

    pub fn decrypt_in_place(
        mut self,
        mc: &mut [u8],
        tag: &Tag<TAG_BYTES>,
        ad: &[u8],
    ) -> Result<(), Error> {
        let state = &mut self.state;
        let mclen = mc.len();
        let adlen = ad.len();

        state.absorb_ad(ad);

        let mut i = 0;
        while i + 64 <= mclen {
            let mut src = [0u8; 64];
            let mut dst = [0u8; 64];
            src.copy_from_slice(&mc[i..i + 64]);
            state.dec(&mut dst, &src);
            mc[i..i + 64].copy_from_slice(&dst);
            i += 64;
        }
        if !mclen.is_multiple_of(64) {
            let remaining = mclen - i;
            let mut tmp = [0u8; 64];
            state.dec_partial(&mut tmp[..remaining], &mc[i..]);
            mc[i..].copy_from_slice(&tmp[..remaining]);
        }

        let tag2 = state.mac::<TAG_BYTES>(adlen as u64, mclen as u64);
        let mut acc = 0u8;
        for (a, b) in tag.iter().zip(tag2.iter()) {
            acc |= a ^ b;
        }
        if acc != 0 {
            mc.fill(0xaa);
            return Err(Error::InvalidTag);
        }
        Ok(())
    }

    pub fn stream(mut self, out: &mut [u8]) {
        self.state.stream(out);
    }

    #[cfg(feature = "std")]
    pub fn stream_xor(self, m: &[u8]) -> Vec<u8> {
        let mut out = m.to_vec();
        self.stream_xor_in_place(&mut out);
        out
    }

    pub fn stream_xor_in_place(mut self, mc: &mut [u8]) {
        self.state.stream_xor(mc);
    }
}

impl<const TAG_BYTES: usize> fmt::Debug for Aegis256X4<TAG_BYTES> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Aegis256X4").finish_non_exhaustive()
    }
}
