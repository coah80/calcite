use core::fmt;

use super::{AesBlock, AesBlock2};
pub use crate::Error;

pub type Key = [u8; 32];

pub type Nonce = [u8; 32];

pub type Tag<const TAG_BYTES: usize> = [u8; TAG_BYTES];

#[derive(Clone, Copy)]
struct State {
    s0: AesBlock2,
    s1: AesBlock2,
    s2: AesBlock2,
    s3: AesBlock2,
    s4: AesBlock2,
    s5: AesBlock2,
}

impl State {
    #[inline(always)]
    fn update(&mut self, m: AesBlock2) {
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

        let ctx0 = AesBlock::from_bytes(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let ctx1 = AesBlock::from_bytes(&[1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

        let k0n0_2 = AesBlock2::from_blocks(k0n0, k0n0);
        let k1n1_2 = AesBlock2::from_blocks(k1n1, k1n1);
        let c0_2 = AesBlock2::from_blocks(c0, c0);
        let c1_2 = AesBlock2::from_blocks(c1, c1);
        let k0c0_2 = AesBlock2::from_blocks(k0c0, k0c0);
        let k1c1_2 = AesBlock2::from_blocks(k1c1, k1c1);
        let ctx = AesBlock2::from_blocks(ctx0, ctx1);
        let k0_2 = AesBlock2::from_blocks(k0, k0);
        let k1_2 = AesBlock2::from_blocks(k1, k1);

        let mut state = State {
            s0: k0n0_2,
            s1: k1n1_2,
            s2: c1_2,
            s3: c0_2,
            s4: k0c0_2,
            s5: k1c1_2,
        };

        for _ in 0..4 {
            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k0_2);

            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k1_2);

            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k0n0_2);

            state.s3 = state.s3.xor(ctx);
            state.s5 = state.s5.xor(ctx);
            state.update(k1n1_2);
        }

        state
    }

    #[inline(always)]
    fn absorb(&mut self, src: &[u8; 32]) {
        let m = AesBlock2::from_blocks(
            AesBlock::from_bytes(&src[0..16]),
            AesBlock::from_bytes(&src[16..32]),
        );
        self.update(m);
    }

    #[inline(always)]
    fn xor_keystream(&mut self, mc: &mut [u8]) {
        let mut z = [0u8; 32];
        self.enc(&mut z, &[0u8; 32]);
        for (byte, z) in mc.iter_mut().zip(z) {
            *byte ^= z;
        }
    }

    fn stream(&mut self, out: &mut [u8]) {
        let (blocks, last) = out.as_chunks_mut::<32>();
        for block in blocks {
            self.enc(block, &[0u8; 32]);
        }
        last.fill(0);
        self.xor_keystream(last);
    }

    fn stream_xor(&mut self, mc: &mut [u8]) {
        let (blocks, last) = mc.as_chunks_mut::<32>();
        for block in blocks {
            self.xor_keystream(block);
        }
        self.xor_keystream(last);
    }

    fn absorb_ad(&mut self, ad: &[u8]) {
        let mut src = [0u8; 32];
        let mut i = 0;
        while i + 32 <= ad.len() {
            src.copy_from_slice(&ad[i..][..32]);
            self.absorb(&src);
            i += 32;
        }
        if !ad.len().is_multiple_of(32) {
            src.fill(0);
            src[..ad.len() % 32].copy_from_slice(&ad[i..]);
            self.absorb(&src);
        }
    }

    #[inline(always)]
    fn keystream(&self) -> AesBlock2 {
        self.s1.xor(self.s4).xor(self.s5).xor(self.s2.and(self.s3))
    }

    #[inline(always)]
    fn enc(&mut self, dst: &mut [u8; 32], src: &[u8; 32]) {
        let z = self.keystream();

        let m = AesBlock2::from_blocks(
            AesBlock::from_bytes(&src[0..16]),
            AesBlock::from_bytes(&src[16..32]),
        );

        let c = m.xor(z);
        let (c0, c1) = c.as_blocks();
        dst[0..16].copy_from_slice(&c0.to_bytes());
        dst[16..32].copy_from_slice(&c1.to_bytes());

        self.update(m);
    }

    #[inline(always)]
    fn dec(&mut self, dst: &mut [u8; 32], src: &[u8; 32]) {
        let z = self.keystream();

        let c = AesBlock2::from_blocks(
            AesBlock::from_bytes(&src[0..16]),
            AesBlock::from_bytes(&src[16..32]),
        );

        let m = c.xor(z);
        let (m0, m1) = m.as_blocks();
        dst[0..16].copy_from_slice(&m0.to_bytes());
        dst[16..32].copy_from_slice(&m1.to_bytes());

        self.update(m);
    }

    #[inline(always)]
    fn dec_partial(&mut self, dst: &mut [u8], src: &[u8]) {
        let len = src.len();
        debug_assert!(len < 32);

        let z = self.keystream();
        let (z0, z1) = z.as_blocks();

        let mut pad = [0u8; 32];
        pad[..len].copy_from_slice(src);

        let mut out = [0u8; 32];
        let p0 = AesBlock::from_bytes(&pad[0..16]).xor(z0);
        let p1 = AesBlock::from_bytes(&pad[16..32]).xor(z1);
        out[0..16].copy_from_slice(&p0.to_bytes());
        out[16..32].copy_from_slice(&p1.to_bytes());

        dst[..len].copy_from_slice(&out[..len]);

        let mut msg_pad = [0u8; 32];
        msg_pad[..len].copy_from_slice(&out[..len]);
        let m = AesBlock2::from_blocks(
            AesBlock::from_bytes(&msg_pad[0..16]),
            AesBlock::from_bytes(&msg_pad[16..32]),
        );
        self.update(m);
    }

    #[inline(always)]
    fn mac<const TAG_BYTES: usize>(&mut self, adlen: u64, mlen: u64) -> Tag<TAG_BYTES> {
        let mut sizes = [0u8; 16];
        sizes[..8].copy_from_slice(&(adlen * 8).to_le_bytes());
        sizes[8..16].copy_from_slice(&(mlen * 8).to_le_bytes());
        let u = AesBlock::from_bytes(&sizes);

        let (s30, s31) = self.s3.as_blocks();
        let t0 = s30.xor(u);
        let t1 = s31.xor(u);
        let t = AesBlock2::from_blocks(t0, t1);

        for _ in 0..7 {
            self.update(t);
        }

        let (s00, s01) = self.s0.as_blocks();
        let (s10, s11) = self.s1.as_blocks();
        let (s20, s21) = self.s2.as_blocks();
        let (s30, s31) = self.s3.as_blocks();
        let (s40, s41) = self.s4.as_blocks();
        let (s50, s51) = self.s5.as_blocks();

        let mut tag = [0u8; TAG_BYTES];
        if TAG_BYTES == 16 {
            let t0 = s00.xor(s10).xor(s20).xor(s30).xor(s40).xor(s50);
            let t1 = s01.xor(s11).xor(s21).xor(s31).xor(s41).xor(s51);
            tag.copy_from_slice(&t0.xor(t1).to_bytes()[..TAG_BYTES]);
        } else {
            let t0_lo = s00.xor(s10).xor(s20);
            let t1_lo = s01.xor(s11).xor(s21);
            let t0_hi = s30.xor(s40).xor(s50);
            let t1_hi = s31.xor(s41).xor(s51);
            tag[..16].copy_from_slice(&t0_lo.xor(t1_lo).to_bytes());
            tag[16..].copy_from_slice(&t0_hi.xor(t1_hi).to_bytes());
        }
        tag
    }
}

#[derive(Clone, Copy)]
pub struct Aegis256X2<const TAG_BYTES: usize> {
    state: State,
}

impl<const TAG_BYTES: usize> Aegis256X2<TAG_BYTES> {
    pub fn new(key: &Key, nonce: &Nonce) -> Self {
        debug_assert!(TAG_BYTES == 16 || TAG_BYTES == 32);
        Aegis256X2 {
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
        while i + 32 <= mlen {
            let mut src = [0u8; 32];
            let mut dst = [0u8; 32];
            src.copy_from_slice(&m[i..i + 32]);
            state.enc(&mut dst, &src);
            c[i..i + 32].copy_from_slice(&dst);
            i += 32;
        }
        if !mlen.is_multiple_of(32) {
            let mut src = [0u8; 32];
            let mut dst = [0u8; 32];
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
        while i + 32 <= mclen {
            let mut src = [0u8; 32];
            let mut dst = [0u8; 32];
            src.copy_from_slice(&mc[i..i + 32]);
            state.enc(&mut dst, &src);
            mc[i..i + 32].copy_from_slice(&dst);
            i += 32;
        }
        if !mclen.is_multiple_of(32) {
            let mut src = [0u8; 32];
            let mut dst = [0u8; 32];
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
        while i + 32 <= clen {
            let mut src = [0u8; 32];
            let mut dst = [0u8; 32];
            src.copy_from_slice(&c[i..i + 32]);
            state.dec(&mut dst, &src);
            m[i..i + 32].copy_from_slice(&dst);
            i += 32;
        }
        if !clen.is_multiple_of(32) {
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
        while i + 32 <= mclen {
            let mut src = [0u8; 32];
            let mut dst = [0u8; 32];
            src.copy_from_slice(&mc[i..i + 32]);
            state.dec(&mut dst, &src);
            mc[i..i + 32].copy_from_slice(&dst);
            i += 32;
        }
        if !mclen.is_multiple_of(32) {
            let remaining = mclen - i;
            let mut tmp = [0u8; 32];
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

impl<const TAG_BYTES: usize> fmt::Debug for Aegis256X2<TAG_BYTES> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Aegis256X2").finish_non_exhaustive()
    }
}
