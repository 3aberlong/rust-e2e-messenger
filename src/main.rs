use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State},
    response::IntoResponse,
    routing::get,
    Router,
};
use dashmap::DashMap;
use futures::{sink::SinkExt, stream::StreamExt};
use serde::{Deserialize, Serialize};
use sqlx::{postgres::PgPoolOptions, Pool, Postgres};
use std::{env, net::SocketAddr, sync::Arc};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type")]
enum ClientMessage {
    Register { 
        username: String, 
        password: String, // Добавили поле для пароля
        public_key: Vec<u8> 
    },
    Send { to: Uuid, payload: Vec<u8>, nonce: Vec<u8> },
}

#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "type")]
enum ServerResponse {
    Registered { id: Uuid },
    NewMessage { from: Uuid, payload: Vec<u8>, nonce: Vec<u8> },
    Error { message: String },
}

struct AppState {
    pool: Pool<Postgres>,
    online_users: DashMap<Uuid, mpsc::UnboundedSender<Message>>,
}
type SharedState = Arc<AppState>;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();
    dotenvy::dotenv().ok(); 
    
    let db_url = env::var("DATABASE_URL").expect("❌ DATABASE_URL не найден");
    println!("🗄️ Подключаемся к базе данных...");
    
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .expect("❌ Ошибка подключения к БД");

    let state = Arc::new(AppState {
        pool,
        online_users: DashMap::new(),
    });

    let app = Router::new()
        .route("/", get(|| async { "Messenger Core is Online" }))
        .route("/ws", get(handler))
        .with_state(state); 

    let addr = SocketAddr::from(([0, 0, 0, 0], 8080));
    println!("🚀 Сервер запущен на: {}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn handler(ws: WebSocketUpgrade, State(state): State<SharedState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: SharedState) {
    let (mut sender, mut receiver) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();

    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(msg).await.is_err() {
                break;
            }
        }
    });

    let mut current_user_id: Option<Uuid> = None;

    while let Some(Ok(Message::Text(text))) = receiver.next().await {
        let client_msg: Result<ClientMessage, _> = serde_json::from_str(&text);

        match client_msg {
            Ok(ClientMessage::Register { username, password, public_key }) => {
                // 1. Ищем, есть ли уже такой пользователь и берем его хэш пароля
                let existing_user = sqlx::query!(
                    "SELECT id, password_hash FROM users WHERE username = $1", 
                    username
                )
                .fetch_optional(&state.pool)
                .await
                .ok()
                .flatten();

                let user_id = if let Some(row) = existing_user {
                    // 2. Пользователь найден -> Проверяем пароль
                    if bcrypt::verify(&password, &row.password_hash).unwrap_or(false) {
                        row.id
                    } else {
                        // ПАРОЛЬ НЕВЕРНЫЙ
                        let resp = ServerResponse::Error { message: "AUTH_FAILED: Неверный пароль".into() };
                        let _ = tx.send(Message::Text(serde_json::to_string(&resp).unwrap()));
                        println!("⚠️ Попытка входа с неверным паролем: {}", username);
                        continue; 
                    }
                } else {
                    // 3. Пользователь не найден -> РЕГИСТРАЦИЯ
                    let new_id = Uuid::new_v4();
                    // Хэшируем пароль (cost 4 оптимально для теста)
                    let hashed_pass = bcrypt::hash(&password, 4).expect("Ошибка хэширования");
                    
                    let res = sqlx::query!(
                        "INSERT INTO users (id, username, password_hash, public_key) VALUES ($1, $2, $3, $4)",
                        new_id, username, hashed_pass, &public_key
                    )
                    .execute(&state.pool)
                    .await;

                    if res.is_err() {
                        let resp = ServerResponse::Error { message: "Ошибка регистрации в БД".into() };
                        let _ = tx.send(Message::Text(serde_json::to_string(&resp).unwrap()));
                        continue;
                    }
                    new_id
                };

                // 4. Авторизуем пользователя на сервере
                current_user_id = Some(user_id);
                state.online_users.insert(user_id, tx.clone());
                
                let resp = ServerResponse::Registered { id: user_id };
                let _ = tx.send(Message::Text(serde_json::to_string(&resp).unwrap()));
                println!("🟢 Онлайн: {} ({})", username, user_id);

                // 5. Выгружаем оффлайн-сообщения
                let unread = sqlx::query!(
                    "SELECT id, sender_id, payload, nonce FROM messages WHERE receiver_id = $1 AND delivered = false",
                    user_id
                )
                .fetch_all(&state.pool)
                .await;

                if let Ok(messages) = unread {
                    for msg in messages {
                        let fwd_msg = ServerResponse::NewMessage {
                            from: msg.sender_id,
                            payload: msg.payload,
                            nonce: msg.nonce,
                        };
                        let _ = tx.send(Message::Text(serde_json::to_string(&fwd_msg).unwrap()));
                        
                        let _ = sqlx::query!("UPDATE messages SET delivered = true WHERE id = $1", msg.id)
                            .execute(&state.pool)
                            .await;
                    }
                    println!("📦 Доставлены оффлайн-сообщения для {}", user_id);
                }
            }

            Ok(ClientMessage::Send { to, payload, nonce }) => {
                if let Some(sender_id) = current_user_id {
                    if let Some(recipient_entry) = state.online_users.get(&to) {
                        let fwd_msg = ServerResponse::NewMessage {
                            from: sender_id,
                            payload,
                            nonce,
                        };
                        let _ = recipient_entry.value().send(Message::Text(serde_json::to_string(&fwd_msg).unwrap()));
                        println!("📨 Сообщение: {} -> {}", sender_id, to);
                    } else {
                        // Сохраняем в БД оффлайн
                        let msg_id = Uuid::new_v4();
                        let _ = sqlx::query!(
                            "INSERT INTO messages (id, sender_id, receiver_id, payload, nonce) VALUES ($1, $2, $3, $4, $5)",
                            msg_id, sender_id, to, &payload, &nonce
                        )
                        .execute(&state.pool)
                        .await;
                        println!("💾 Сохранено оффлайн: {} -> {}", sender_id, to);
                    }
                }
            }
            Err(e) => println!("⚠️ Ошибка парсинга: {}", e),
        }
    }

    if let Some(id) = current_user_id {
        state.online_users.remove(&id);
        println!("🔴 Оффлайн: {}", id);
    }
    send_task.abort();
}