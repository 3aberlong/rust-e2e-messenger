use shared_crypto::{generate_keypair, compute_shared_secret, encrypt_message, decrypt_message};
use x25519_dalek::{StaticSecret, PublicKey};

// 1. Генерация ключей при входе в систему
#[tauri::command]
fn gen_keys() -> (Vec<u8>, Vec<u8>) {
    let (secret, public) = generate_keypair();
    // Возвращаем (приватный_ключ, публичный_ключ) в виде массивов байт для JS
    (secret.to_bytes().to_vec(), public.as_bytes().to_vec())
}

// 2. Вычисление общего секрета (Shared Secret) для общения с конкретным собеседником
#[tauri::command]
fn get_shared_secret(secret_bytes: Vec<u8>, public_bytes: Vec<u8>) -> Vec<u8> {
    let secret_arr: [u8; 32] = secret_bytes.try_into().unwrap();
    let public_arr: [u8; 32] = public_bytes.try_into().unwrap();
    
    let secret = StaticSecret::from(secret_arr);
    let public = PublicKey::from(public_arr);
    
    compute_shared_secret(&secret, &public).to_vec()
}

// 3. Шифрование сообщения перед отправкой на сервер
#[tauri::command]
fn encrypt_msg(shared_secret: Vec<u8>, text: String) -> (Vec<u8>, Vec<u8>) {
    let secret_arr: [u8; 32] = shared_secret.try_into().unwrap();
    encrypt_message(&secret_arr, &text) // Возвращает (payload, nonce)
}

// 4. Расшифровка входящего пакета
#[tauri::command]
fn decrypt_msg(shared_secret: Vec<u8>, nonce: Vec<u8>, payload: Vec<u8>) -> Option<String> {
    let secret_arr: [u8; 32] = shared_secret.try_into().unwrap();
    decrypt_message(&secret_arr, &nonce, &payload)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        // Регистрируем все наши новые команды, чтобы JS мог их видеть
        .invoke_handler(tauri::generate_handler![
            gen_keys, 
            get_shared_secret, 
            encrypt_msg, 
            decrypt_msg
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}