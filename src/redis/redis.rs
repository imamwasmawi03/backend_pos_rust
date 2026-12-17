use redis::aio::MultiplexedConnection;
use redis::{Client, RedisResult};
use std::env;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

/// Batas waktu membuat koneksi baru ke Redis.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Jeda sebelum mencoba menyambung ulang setelah kegagalan koneksi.
const RETRY_BACKOFF: Duration = Duration::from_secs(30);
/// Jeda singkat setelah koneksi yang sudah ada terbukti rusak.
const RECONNECT_BACKOFF: Duration = Duration::from_secs(5);

#[derive(Default)]
struct ConnectionState {
    connection: Option<MultiplexedConnection>,
    retry_after: Option<Instant>,
}

fn unavailable_error() -> redis::RedisError {
    io::Error::other("redis unavailable (retry backoff)").into()
}

#[derive(Clone)]
pub struct RedisManager {
    client: Client,
    state: Arc<Mutex<ConnectionState>>,
}

impl RedisManager {
    /// Membuat manager tanpa menyentuh jaringan.
    ///
    /// Koneksi dibuat malas (lazy) pada operasi pertama. Dengan begitu server
    /// tetap bisa start walaupun Redis sedang mati; pemanggil menerima error
    /// yang bisa ditangani alih-alih proses ikut berhenti saat startup.
    pub async fn new() -> RedisResult<Self> {
        let redis_url =
            env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string());

        let client = Client::open(redis_url)?;

        Ok(Self {
            client,
            state: Arc::new(Mutex::new(ConnectionState::default())),
        })
    }

    /// Ambil koneksi yang siap dipakai, atau buat baru bila belum ada.
    async fn connection(&self) -> RedisResult<MultiplexedConnection> {
        let mut state = self.state.lock().await;

        if let Some(connection) = &state.connection {
            return Ok(connection.clone());
        }

        if let Some(retry_after) = state.retry_after {
            if Instant::now() < retry_after {
                return Err(unavailable_error());
            }
        }

        match tokio::time::timeout(
            CONNECT_TIMEOUT,
            self.client.get_multiplexed_async_connection(),
        )
        .await
        {
            Ok(Ok(connection)) => {
                state.connection = Some(connection.clone());
                state.retry_after = None;
                Ok(connection)
            }
            Ok(Err(error)) => {
                state.retry_after = Some(Instant::now() + RETRY_BACKOFF);
                Err(error)
            }
            Err(_) => {
                state.retry_after = Some(Instant::now() + RETRY_BACKOFF);
                Err(io::Error::new(io::ErrorKind::TimedOut, "redis connect timed out").into())
            }
        }
    }

    /// Buang koneksi yang sudah rusak agar operasi berikutnya menyambung ulang.
    async fn invalidate(&self) {
        let mut state = self.state.lock().await;
        state.connection = None;
        state.retry_after = Some(Instant::now() + RECONNECT_BACKOFF);
    }

    pub async fn test_connection(&self) -> RedisResult<()> {
        let mut conn = self.connection().await?;

        let result: RedisResult<String> = redis::cmd("PING").query_async(&mut conn).await;

        match result {
            Ok(_) => Ok(()),
            Err(error) => {
                self.invalidate().await;
                Err(error)
            }
        }
    }

    pub async fn set(&self, key: &str, value: &str, ttl: usize) -> RedisResult<()> {
        let mut conn = self.connection().await?;

        let result: RedisResult<()> = async {
            let _: () = redis::cmd("SET")
                .arg(key)
                .arg(value)
                .query_async(&mut conn)
                .await?;

            if ttl > 0 {
                let _: () = redis::cmd("EXPIRE")
                    .arg(key)
                    .arg(ttl as i64)
                    .query_async(&mut conn)
                    .await?;
            }

            Ok(())
        }
        .await;

        if result.is_err() {
            self.invalidate().await;
        }

        result
    }

    pub async fn get(&self, key: &str) -> RedisResult<String> {
        let mut conn = self.connection().await?;

        let result: RedisResult<String> = redis::cmd("GET").arg(key).query_async(&mut conn).await;

        if result.is_err() {
            self.invalidate().await;
        }

        result
    }

    pub async fn del(&self, key: &str) -> RedisResult<()> {
        let mut conn = self.connection().await?;

        let result: RedisResult<i64> = redis::cmd("DEL").arg(key).query_async(&mut conn).await;

        if result.is_err() {
            self.invalidate().await;
        }

        result.map(|_| ())
    }

    /// Sliding window rate limiter
    pub async fn check_rate_limit(
        &self,
        key: &str,
        max_requests: i64,
        window_seconds: i64,
    ) -> RedisResult<(bool, i64)> {
        let mut conn = self.connection().await?;

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        let script = redis::Script::new(
            r#"
            local key = KEYS[1]
            local now = tonumber(ARGV[1])
            local window = tonumber(ARGV[2])
            local max = tonumber(ARGV[3])

            redis.call('ZREMRANGEBYSCORE', key, 0, now - window)

            local current = redis.call('ZCARD', key)

            if current >= max then
                return {0, max - current}
            end

            redis.call('ZADD', key, now, now)
            redis.call('EXPIRE', key, window)

            return {1, max - current - 1}
            "#,
        );

        let result: RedisResult<(i64, i64)> = script
            .key(key)
            .arg(now)
            .arg(window_seconds)
            .arg(max_requests)
            .invoke_async(&mut conn)
            .await;

        match result {
            Ok(result) => Ok((result.0 == 1, result.1)),
            Err(error) => {
                self.invalidate().await;
                Err(error)
            }
        }
    }

    /// Fixed window rate limiter
    pub async fn check_rate_limit_fixed(
        &self,
        key: &str,
        max_requests: i64,
        window_seconds: usize,
    ) -> RedisResult<(bool, i64)> {
        let mut conn = self.connection().await?;

        let counter_key = format!("rate_limit:{}", key);

        let current: i64 = redis::cmd("GET")
            .arg(&counter_key)
            .query_async(&mut conn)
            .await
            .unwrap_or(0);

        if current >= max_requests {
            return Ok((false, 0));
        }

        let result: RedisResult<i64> = if current == 0 {
            let (count, _): (i64, ()) = redis::pipe()
                .atomic()
                .cmd("INCR")
                .arg(&counter_key)
                .cmd("EXPIRE")
                .arg(&counter_key)
                .arg(window_seconds)
                .query_async(&mut conn)
                .await?;

            Ok(count)
        } else {
            redis::cmd("INCR")
                .arg(&counter_key)
                .query_async(&mut conn)
                .await
        };

        match result {
            Ok(count) => Ok((count <= max_requests, max_requests - count)),
            Err(error) => {
                self.invalidate().await;
                Err(error)
            }
        }
    }
}
