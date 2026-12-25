//! What the torrent library asks of its hashes (librqbit-sha1-wrapper, Apache-2.0), answered by
//! ring, which this app already has. The original brings a second one that is written in C.

use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY, SHA256};

pub trait ISha1 {
    fn new() -> Self;
    fn update(&mut self, buf: &[u8]);
    fn finish(self) -> [u8; 20];
}

pub trait ISha256 {
    fn new() -> Self;
    fn update(&mut self, buf: &[u8]);
    fn finish(self) -> [u8; 32];

    fn finish_id32(self) -> [u8; 32]
    where
        Self: Sized,
    {
        self.finish()
    }
}

pub struct Sha1(Context);

impl ISha1 for Sha1 {
    fn new() -> Self {
        Sha1(Context::new(&SHA1_FOR_LEGACY_USE_ONLY))
    }

    fn update(&mut self, buf: &[u8]) {
        self.0.update(buf);
    }

    fn finish(self) -> [u8; 20] {
        self.0.finish().as_ref().try_into().expect("twenty bytes")
    }
}

pub struct Sha256(Context);

impl ISha256 for Sha256 {
    fn new() -> Self {
        Sha256(Context::new(&SHA256))
    }

    fn update(&mut self, buf: &[u8]) {
        self.0.update(buf);
    }

    fn finish(self) -> [u8; 32] {
        self.0.finish().as_ref().try_into().expect("thirty two bytes")
    }
}
