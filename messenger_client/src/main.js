console.log("СИСТЕМА: main.js успешно загружен. Киберпанк-интерфейс активирован!");
import { invoke } from "@tauri-apps/api/core";

// Глобальные переменные
let ws;
let myPrivateKey = null;
let myPublicKey = null;
let currentUser = "";

// ==========================================
// 1. ИНИЦИАЛИЗАЦИЯ (Запуск при старте)
// ==========================================
async function init() {
    try {
        // Заранее генерируем ключи через Rust-ядро, чтобы не ждать при входе
        const keys = await invoke("gen_keys");
        myPrivateKey = keys[0];
        myPublicKey = keys[1];
        console.log("🔑 Локальные E2E ключи успешно сгенерированы.");

        // Подключаемся к нашему Rust-бэкенду
        ws = new WebSocket("ws://127.0.0.1:8080/ws");

        ws.onopen = () => {
            const status = document.getElementById('status');
            status.innerText = "СЕРВЕР НАЙДЕН (ОЖИДАНИЕ ВХОДА)";
            status.style.color = "#ffa500"; // Оранжевый, пока не вошли
            console.log("📡 Соединение с сервером установлено.");
        };

        // Слушаем ответы от сервера
        ws.onmessage = async (e) => {
            const data = JSON.parse(e.data);

            // ОШИБКА АВТОРИЗАЦИИ
            if (data.type === "Error") {
                showAuthError(data.message || "Ошибка: Неверный пароль!");
            } 
            // УСПЕШНЫЙ ВХОД / РЕГИСТРАЦИЯ
            else if (data.type === "Registered") {
                handleSuccessfulLogin(data.id);
            } 
            // ВХОДЯЩЕЕ ЗАШИФРОВАННОЕ СООБЩЕНИЕ
            else if (data.type === "NewMessage") {
                await handleIncomingMessage(data);
            }
        };

        ws.onclose = () => {
            const status = document.getElementById('status');
            status.innerText = "ОТКЛЮЧЕН";
            status.style.color = "#ff3333";
            status.style.textShadow = "none";
        };

    } catch (err) {
        console.error("Критическая ошибка инициализации:", err);
        showAuthError("Ошибка связи с ядром безопасности!");
    }
}

// Запускаем инициализацию сразу при загрузке окна
init();

// ==========================================
// 2. ЛОГИКА АВТОРИЗАЦИИ И АНИМАЦИИ
// ==========================================
window.login = async function() {
    const user = document.getElementById("username").value.trim();
    const pass = document.getElementById("password").value;

    if (!user || !pass) {
        showAuthError("Заполните логин и пароль!");
        return;
    }

    if (!ws || ws.readyState !== WebSocket.OPEN) {
        showAuthError("Нет связи с сервером!");
        return;
    }

    // Меняем кнопку, показываем процесс
    const btn = document.getElementById("login_btn");
    btn.innerText = "Аутентификация...";
    document.getElementById("auth_error").style.display = "none";
    
    currentUser = user; // Запоминаем имя

    // Отправляем пакет на сервер (Rust сам решит: это вход или рега)
    const registerMsg = {
        type: "Register",
        username: user,
        password: pass,
        public_key: Array.from(myPublicKey)
    };

    ws.send(JSON.stringify(registerMsg));
};

function handleSuccessfulLogin(uuid) {
    const authBox = document.getElementById("auth_section");
    const userInfo = document.getElementById("user_info");
    
    // 1. Анимация: прячем форму входа
    authBox.classList.add("hide-anim");
    
    setTimeout(() => {
        authBox.style.display = "none";
        // 2. Анимация: показываем профиль
        userInfo.classList.add("show-anim"); 
    }, 400);

    // Заполняем данные
    document.getElementById("display_name").innerText = currentUser;
    document.getElementById("my_id").innerText = uuid;
    
    const status = document.getElementById("status");
    status.innerText = "ОНЛАЙН";
    status.style.color = "#00ff41";
    status.style.textShadow = "0 0 10px #00ff41";

    // Выводим системное сообщение в чат
    appendMessage("Система", `Доступ разрешен. E2E ключи активны.<br>Твой публичный ключ (передай собеседнику):<br><span style="font-size: 9px; color: #555;">${myPublicKey.join(',')}</span>`, "system");
}

function showAuthError(text) {
    const authBox = document.getElementById("auth_section");
    const errSpan = document.getElementById("auth_error");
    const btn = document.getElementById("login_btn");
    
    // Сбрасываем и запускаем анимацию тряски
    authBox.classList.remove("error-shake");
    void authBox.offsetWidth; // Хак для перезапуска CSS анимации
    authBox.classList.add("error-shake");
    
    errSpan.innerText = text;
    errSpan.style.display = "block";
    btn.innerText = "Войти / Регистрация";
}

// ==========================================
// 3. ОТПРАВКА И ПРИЕМ СООБЩЕНИЙ (ШИФРОВАНИЕ)
// ==========================================
window.sendMessage = async function() {
    const to = document.getElementById('target_uuid').value.trim();
    const targetPubKeyStr = document.getElementById('target_pubkey').value.trim();
    const text = document.getElementById('msg_text').value.trim();

    if (!to || !targetPubKeyStr || !text) {
        return alert("Заполните UUID, публичный ключ собеседника и текст!");
    }

    const targetPubKey = targetPubKeyStr.split(',').map(Number);

    try {
        // 1. Считаем общий секрет
        const sharedSecret = await invoke("get_shared_secret", {
            secretBytes: myPrivateKey,
            publicBytes: targetPubKey
        });

        // 2. Шифруем
        const [payload, nonce] = await invoke("encrypt_msg", {
            sharedSecret: sharedSecret,
            text: text
        });

        // 3. Отправляем байты
        ws.send(JSON.stringify({
            type: "Send",
            to: to,
            payload: payload,
            nonce: nonce 
        }));
        
        // Рисуем свой баббл в чате
        appendMessage(currentUser, text, "self");
        document.getElementById('msg_text').value = ""; // Очищаем поле
        
    } catch (err) {
        console.error("Ошибка шифрования:", err);
        appendMessage("Ошибка", "Не удалось зашифровать пакет. Проверь публичный ключ!", "system");
    }
};

async function handleIncomingMessage(data) {
    const senderPubKeyStr = document.getElementById('target_pubkey').value.trim();
    
    if (!senderPubKeyStr) {
        appendMessage("Брандмауэр", "Получен зашифрованный пакет, но у вас не указан публичный ключ отправителя для расшифровки!", "system");
        return;
    }

    const senderPubKey = senderPubKeyStr.split(',').map(Number);

    try {
        // 1. Получаем общий секрет
        const sharedSecret = await invoke("get_shared_secret", {
            secretBytes: myPrivateKey,
            publicBytes: senderPubKey
        });

        // 2. Расшифровываем
        const decryptedText = await invoke("decrypt_msg", {
            sharedSecret: sharedSecret,
            nonce: data.nonce,
            payload: data.payload
        });

        if (decryptedText) {
            appendMessage("Собеседник", decryptedText, "other");
        } else {
            appendMessage("Брандмауэр", "Ошибка расшифровки: ключи не совпадают!", "system");
        }
    } catch (err) {
        console.error("Ошибка дешифровки:", err);
        appendMessage("Система", "Критический сбой дешифровки пакета.", "system");
    }
}

// ==========================================
// 4. ОТРИСОВКА ЧАТА (БАББЛЫ)
// ==========================================
function appendMessage(sender, text, style) {
    const chatBox = document.getElementById("chat_box");
    const msgDiv = document.createElement("div");
    
    // Если это системное сообщение (желтое/нейтральное)
    if (style === "system") {
        msgDiv.style.color = "#ffa500";
        msgDiv.style.fontSize = "11px";
        msgDiv.style.textAlign = "center";
        msgDiv.style.margin = "10px 0";
        msgDiv.innerHTML = `<i>[ ${sender}: ${text} ]</i>`;
    } else {
        // Обычные бабблы (self или other)
        msgDiv.className = `msg ${style}`;
        msgDiv.innerHTML = `
            <div class="msg-header">${sender}</div>
            <div>${text}</div>
        `;
    }
    
    chatBox.appendChild(msgDiv);
    chatBox.scrollTop = chatBox.scrollHeight; // Прокрутка в самый низ
}