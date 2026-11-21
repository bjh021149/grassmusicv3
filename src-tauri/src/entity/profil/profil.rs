use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::Type)]
#[sqlx(type_name = "TEXT")]
#[sqlx(rename_all = "lowercase")]
// sqlx 的 rename 只管数据库；序列化给前端也要小写（Profil.ts 按 'admin' 比较）。
#[serde(rename_all = "lowercase")]
pub enum ProfilRole {
    User,
    Admin,
    Guest,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Profil {
    pub id: i64,
    pub name: String,
    pub avatar: Option<String>,
    pub color: String,
    pub bio: Option<String>,
    pub role: ProfilRole,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: Option<DateTime<Utc>>,
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_serializes_lowercase_for_frontend() {
        // 前端按 'admin'/'user'/'guest' 比较（Profil.ts），序列化必须小写。
        assert_eq!(serde_json::to_string(&ProfilRole::Admin).unwrap(), "\"admin\"");
        assert_eq!(serde_json::to_string(&ProfilRole::User).unwrap(), "\"user\"");
        assert_eq!(serde_json::to_string(&ProfilRole::Guest).unwrap(), "\"guest\"");
    }
}
