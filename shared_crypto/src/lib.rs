use aes_gcm::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Aes256Gcm, Key, Nonce,
};
use x25519_dalek::{PublicKey, StaticSecret};

pub fn generate_keypair() -> (StaticSecret, PublicKey) {
    // Используем OsRng напрямую из aes_gcm, чтобы не тянуть лишних зависимостей
    let secret = StaticSecret::random_from_rng(OsRng);
    let public = PublicKey::from(&secret);
    (secret, public)
}

pub fn compute_shared_secret(secret: &StaticSecret, public: &PublicKey) -> [u8; 32] {
    // StaticSecret позволяет использовать ссылку (&self), ошибка E0507 исчезнет
    secret.diffie_hellman(public).to_bytes()
}

pub fn encrypt_message(shared_secret: &[u8; 32], plaintext: &str) -> (Vec<u8>, Vec<u8>) {
    let key = Key::<Aes256Gcm>::from_slice(shared_secret);
    let cipher = Aes256Gcm::new(key);
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let ciphertext = cipher.encrypt(&nonce, plaintext.as_bytes()).expect("Ошибка шифрования");
    (ciphertext, nonce.to_vec())
}

pub fn decrypt_message(shared_secret: &[u8; 32], nonce_bytes: &[u8], ciphertext: &[u8]) -> Option<String> {
    let key = Key::<Aes256Gcm>::from_slice(shared_secret);
    let cipher = Aes256Gcm::new(key);
    let nonce = Nonce::from_slice(nonce_bytes);
    let plaintext = cipher.decrypt(nonce, ciphertext).ok()?;
    String::from_utf8(plaintext).ok()
}