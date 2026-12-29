use crate::Result;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

fn read_all(path: &Path) -> Result<Vec<u8>> {
    Ok(std::fs::read(path)?)
}

pub fn sha1_hex(data: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

pub fn sha512_hex(data: &[u8]) -> String {
    let mut hasher = Sha512::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

fn hash_reader<D: Digest + Default>(mut reader: impl Read) -> Result<String> {
    let mut hasher = D::default();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn sha1_file_blocking(path: &Path) -> Result<String> {
    hash_reader::<Sha1>(BufReader::new(File::open(path)?))
}

pub fn sha256_file_blocking(path: &Path) -> Result<String> {
    hash_reader::<Sha256>(BufReader::new(File::open(path)?))
}

pub fn sha512_file_blocking(path: &Path) -> Result<String> {
    hash_reader::<Sha512>(BufReader::new(File::open(path)?))
}

pub async fn sha1_file(path: impl AsRef<Path>) -> Result<String> {
    let path = path.as_ref().to_path_buf();
    tokio::task::spawn_blocking(move || sha1_file_blocking(&path)).await?
}

pub async fn sha256_file(path: impl AsRef<Path>) -> Result<String> {
    let path = path.as_ref().to_path_buf();
    tokio::task::spawn_blocking(move || sha256_file_blocking(&path)).await?
}

pub async fn sha512_file(path: impl AsRef<Path>) -> Result<String> {
    let path = path.as_ref().to_path_buf();
    tokio::task::spawn_blocking(move || sha512_file_blocking(&path)).await?
}

pub fn sha256_bytes(data: &[u8]) -> String {
    // Kept for symmetry; reads all bytes only for small payloads (skins, configs).
    let _ = read_all;
    sha256_hex(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(sha512_hex(b"abc").starts_with("ddaf35a193617aba"));
    }
}
