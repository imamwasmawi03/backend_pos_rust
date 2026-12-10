use redis::aio::MultiplexedConnection;
use redis::{Client, RedisResult};
use std::env;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;

#[derive(Clone)]
pub struct RedisManager {
    connection: Arc<Mutex<MultiplexedConnection>>,
}

impl RedisManager {
    pub async fn new() -> RedisResult<Self> {
        let redis_url =
            env::var("REDIS_URL").unwrap_or_else(|_| "redis://129.226.148.92:6379".to_string());

        let client = Client::open(redis_url)?;
        let connection = client.get_multiplexed_async_connection().await?;

        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    pub async fn test_connection(&self) -> RedisResult<()> {
        let mut conn = self.connection.lock().await;

        let _: String = redis::cmd("PING").query_async(&mut *conn).await?;

        Ok(())
    }

    pub async fn set(&self, key: &str, value: &str, ttl: usize) -> RedisResult<()> {
        let mut conn = self.connection.lock().await;

        let _: () = redis::cmd("SET")
            .arg(key)
            .arg(value)
            .query_async(&mut *conn)
            .await?;

        if ttl > 0 {
            let _: () = redis::cmd("EXPIRE")
                .arg(key)
                .arg(ttl as i64)
                .query_async(&mut *conn)
                .await?;
        }

        Ok(())
    }

    pub async fn get(&self, key: &str) -> RedisResult<String> {
        let mut conn = self.connection.lock().await;

        let value: String = redis::cmd("GET").arg(key).query_async(&mut *conn).await?;

        Ok(value)
    }

    pub async fn del(&self, key: &str) -> RedisResult<()> {
        let mut conn = self.connection.lock().await;

        let _: i64 = redis::cmd("DEL").arg(key).query_async(&mut *conn).await?;

        Ok(())
    }

    /// Sliding window rate limiter
    pub async fn check_rate_limit(
        &self,
        key: &str,
        max_requests: i64,
        window_seconds: i64,
    ) -> RedisResult<(bool, i64)> {
        let mut conn = self.connection.lock().await;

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

        let result: (i64, i64) = script
            .key(key)
            .arg(now)
            .arg(window_seconds)
            .arg(max_requests)
            .invoke_async(&mut *conn)
            .await?;

        Ok((result.0 == 1, result.1))
    }

    /// Fixed window rate limiter
    pub async fn check_rate_limit_fixed(
        &self,
        key: &str,
        max_requests: i64,
        window_seconds: usize,
    ) -> RedisResult<(bool, i64)> {
        let mut conn = self.connection.lock().await;

        let counter_key = format!("rate_limit:{}", key);

        let current: i64 = redis::cmd("GET")
            .arg(&counter_key)
            .query_async(&mut *conn)
            .await
            .unwrap_or(0);

        if current >= max_requests {
            return Ok((false, 0));
        }

        let result: i64 = if current == 0 {
            let (count, _): (i64, ()) = redis::pipe()
                .atomic()
                .cmd("INCR")
                .arg(&counter_key)
                .cmd("EXPIRE")
                .arg(&counter_key)
                .arg(window_seconds)
                .query_async(&mut *conn)
                .await?;

            count
        } else {
            redis::cmd("INCR")
                .arg(&counter_key)
                .query_async(&mut *conn)
                .await?
        };

        Ok((result <= max_requests, max_requests - result))
    }
}
