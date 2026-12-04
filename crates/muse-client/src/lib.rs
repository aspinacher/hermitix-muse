use muse_core::{
    Bootstrap, Category, Combo, ComboInput, DeleteResponse, DrawRequest, DrawResponse, Health,
    HistoryPatch, Material, MaterialExport, MaterialImportPayload, MaterialImportResult,
    MaterialInput, MaterialPage, Preference, PreferenceInput, Project, ProjectInput, Purpose,
    PurposeInput, RefreshRequest, RefreshResponse, Tag, TagInput,
};
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum MuseClientError {
    #[error("服务地址无效：{0}")]
    InvalidUrl(String),
    #[error("网络请求失败：{0}")]
    Http(#[from] reqwest::Error),
    #[error("响应解析失败：{0}")]
    Json(#[from] serde_json::Error),
    #[error("服务返回错误（{code}）：{message}")]
    Api {
        code: i64,
        message: String,
        /// 服务端 traceId（诊断关联键）；非信封错误或缺失时为 None。
        trace_id: Option<String>,
    },
}

#[derive(Clone)]
pub struct MuseClient {
    base_url: String,
    token: String,
    http: Client,
}

impl MuseClient {
    pub fn new(
        base_url: impl Into<String>,
        token: impl Into<String>,
    ) -> Result<Self, MuseClientError> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(MuseClientError::InvalidUrl(base_url));
        }
        let http = Client::builder().timeout(Duration::from_secs(75)).build()?;
        Ok(Self {
            base_url,
            token: token.into(),
            http,
        })
    }

    pub fn categories(&self) -> Result<Vec<Category>, MuseClientError> {
        self.get("/api/muse/categories")
    }
    /// 健康检查（契约 HealthEnvelope）：data.status=UP 为在线；连接失败由调用方按错误类型映射退出码。
    pub fn health(&self) -> Result<Health, MuseClientError> {
        self.get("/health")
    }
    /// 启动元数据：数据库分类列表 + 全部业务配置（键 → 当前值）。
    pub fn bootstrap(&self) -> Result<Bootstrap, MuseClientError> {
        self.get("/api/muse/bootstrap")
    }
    /// 词条管理分页检索（V12）：category/keyword/status 传 None 表示不筛；sort 白名单 recent|name；size=0 取服务端设置默认。
    pub fn materials_page(
        &self,
        category: Option<&str>,
        keyword: Option<&str>,
        status: Option<&str>,
        sort: &str,
        page: u32,
        size: u32,
    ) -> Result<MaterialPage, MuseClientError> {
        self.get(&materials_query(category, keyword, status, sort, page, size))
    }
    /// 同 materials_page，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn materials_page_with_trace(
        &self,
        category: Option<&str>,
        keyword: Option<&str>,
        status: Option<&str>,
        sort: &str,
        page: u32,
        size: u32,
    ) -> Result<(MaterialPage, Option<String>), MuseClientError> {
        self.get_envelope(&materials_query(category, keyword, status, sort, page, size))
            .map(|meta| (meta.data, meta.trace_id))
    }
    /// 词条状态切换（V12）：enable=启用 / disable=停用；对所有来源词条开放（管理操作）。
    pub fn set_material_status(&self, id: &str, enable: bool) -> Result<Material, MuseClientError> {
        let action = if enable { "enable" } else { "disable" };
        self.post(
            &format!("/api/muse/materials/{id}?action={action}"),
            &serde_json::json!({}),
        )
    }
    /// 同 set_material_status，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn set_material_status_with_trace(
        &self,
        id: &str,
        enable: bool,
    ) -> Result<(Material, Option<String>), MuseClientError> {
        let action = if enable { "enable" } else { "disable" };
        self.post_empty_envelope(&format!("/api/muse/materials/{id}?action={action}"))
            .map(|meta| (meta.data, meta.trace_id))
    }
    pub fn draw(&self, request: &DrawRequest) -> Result<DrawResponse, MuseClientError> {
        self.post("/api/muse/draws", request)
    }
    /// 抽卡 + 信封元数据（traceId）：CLI json 输出需要完整信封（code/message/traceId）时用。
    pub fn draw_with_trace(
        &self,
        request: &DrawRequest,
    ) -> Result<(DrawResponse, Option<String>), MuseClientError> {
        self.post_envelope("/api/muse/draws", request).map(|meta| (meta.data, meta.trace_id))
    }
    /// 当前用户的项目（抽卡目的的唯一归属）。
    pub fn projects(&self) -> Result<Vec<Project>, MuseClientError> {
        self.get("/api/muse/projects")
    }
    pub fn create_project(&self, input: &ProjectInput) -> Result<Project, MuseClientError> {
        self.post("/api/muse/projects", input)
    }
    pub fn update_project(
        &self,
        id: &str,
        input: &ProjectInput,
    ) -> Result<Project, MuseClientError> {
        self.put(&format!("/api/muse/projects/{id}"), input)
    }
    pub fn archive_project(&self, id: &str) -> Result<Project, MuseClientError> {
        self.post(
            &format!("/api/muse/projects/{id}?action=archive"),
            &serde_json::json!({}),
        )
    }
    pub fn restore_project(&self, id: &str) -> Result<Project, MuseClientError> {
        self.post(
            &format!("/api/muse/projects/{id}?action=restore"),
            &serde_json::json!({}),
        )
    }
    /// 当前用户的抽卡目的（含词条组合）。
    pub fn purposes(&self) -> Result<Vec<Purpose>, MuseClientError> {
        self.get("/api/muse/purposes")
    }
    pub fn create_purpose(&self, input: &PurposeInput) -> Result<Purpose, MuseClientError> {
        self.post("/api/muse/purposes", input)
    }
    pub fn update_purpose(
        &self,
        id: &str,
        input: &PurposeInput,
    ) -> Result<Purpose, MuseClientError> {
        self.put(&format!("/api/muse/purposes/{id}"), input)
    }
    pub fn delete_purpose(&self, id: &str) -> Result<DeleteResponse, MuseClientError> {
        self.delete(&format!("/api/muse/purposes/{id}"))
    }
    /// 组合模板（V13）：槽位序列即配方；组合抽卡通道随 P2 引擎落地。
    pub fn combos(&self) -> Result<Vec<Combo>, MuseClientError> {
        self.get("/api/muse/combos")
    }
    /// 单查组合（含槽位明细）；不存在或无权访问返回资源级错误。
    pub fn combo(&self, id: &str) -> Result<Combo, MuseClientError> {
        self.get(&format!("/api/muse/combos/{id}"))
    }
    pub fn create_combo(&self, input: &ComboInput) -> Result<Combo, MuseClientError> {
        self.post("/api/muse/combos", input)
    }
    pub fn update_combo(&self, id: &str, input: &ComboInput) -> Result<Combo, MuseClientError> {
        self.put(&format!("/api/muse/combos/{id}"), input)
    }
    pub fn delete_combo(&self, id: &str) -> Result<DeleteResponse, MuseClientError> {
        self.delete(&format!("/api/muse/combos/{id}"))
    }
    /// 组合停用/启用：DISABLED 组合不可抽卡。
    pub fn set_combo_status(&self, id: &str, enable: bool) -> Result<Combo, MuseClientError> {
        let action = if enable { "enable" } else { "disable" };
        self.post(
            &format!("/api/muse/combos/{id}?action={action}"),
            &serde_json::json!({}),
        )
    }
    /// 当前用户的抽卡偏好（purposeId 查询参数可选过滤；传 "*" 仅列全局偏好）。
    pub fn preferences(
        &self,
        purpose_id: Option<&str>,
    ) -> Result<Vec<Preference>, MuseClientError> {
        match purpose_id {
            Some(value) => self.get(&format!(
                "/api/muse/preferences?purposeId={}",
                url_component(value)
            )),
            None => self.get("/api/muse/preferences"),
        }
    }
    pub fn create_preference(
        &self,
        input: &PreferenceInput,
    ) -> Result<Preference, MuseClientError> {
        self.post("/api/muse/preferences", input)
    }
    pub fn update_preference(
        &self,
        id: &str,
        input: &PreferenceInput,
    ) -> Result<Preference, MuseClientError> {
        self.put(&format!("/api/muse/preferences/{id}"), input)
    }
    pub fn delete_preference(&self, id: &str) -> Result<DeleteResponse, MuseClientError> {
        self.delete(&format!("/api/muse/preferences/{id}"))
    }
    /// 全部结构化标签（含 MERGED/DISABLED 行；读时归一由服务端筛选逻辑处理）。
    pub fn tags(&self) -> Result<Vec<Tag>, MuseClientError> {
        self.get("/api/muse/tags")
    }
    pub fn create_tag(&self, input: &TagInput) -> Result<Tag, MuseClientError> {
        self.post("/api/muse/tags", input)
    }
    /// 标签管理操作：action = rename|merge|disable|restore（rename 需 name，merge 需 target_id）。
    pub fn tag_action(
        &self,
        id: &str,
        action: &str,
        name: Option<&str>,
        target_id: Option<&str>,
    ) -> Result<Tag, MuseClientError> {
        let mut url = format!("/api/muse/tags/{id}?action={}", url_component(action));
        if let Some(value) = name {
            url.push_str(&format!("&name={}", url_component(value)));
        }
        if let Some(value) = target_id {
            url.push_str(&format!("&targetId={}", url_component(value)));
        }
        self.post_empty(&url)
    }
    pub fn refresh(&self, request: &RefreshRequest) -> Result<RefreshResponse, MuseClientError> {
        self.post("/api/muse/materials/refresh", request)
    }
    /// 同 refresh，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn refresh_with_trace(
        &self,
        request: &RefreshRequest,
    ) -> Result<(RefreshResponse, Option<String>), MuseClientError> {
        self.post_body_envelope("/api/muse/materials/refresh", request)
            .map(|meta| (meta.data, meta.trace_id))
    }
    pub fn history(&self, limit: u32) -> Result<Vec<DrawResponse>, MuseClientError> {
        self.history_filtered(limit, false)
    }
    pub fn history_filtered(
        &self,
        limit: u32,
        favorite_only: bool,
    ) -> Result<Vec<DrawResponse>, MuseClientError> {
        self.get(&history_query(limit, favorite_only))
    }
    /// 同 history_filtered，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn history_filtered_with_trace(
        &self,
        limit: u32,
        favorite_only: bool,
    ) -> Result<(Vec<DrawResponse>, Option<String>), MuseClientError> {
        self.get_envelope(&history_query(limit, favorite_only))
            .map(|meta| (meta.data, meta.trace_id))
    }
    pub fn create_material(&self, input: &MaterialInput) -> Result<Material, MuseClientError> {
        self.post("/api/muse/materials", input)
    }
    /// 同 create_material，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn create_material_with_trace(
        &self,
        input: &MaterialInput,
    ) -> Result<(Material, Option<String>), MuseClientError> {
        self.post_body_envelope("/api/muse/materials", input)
            .map(|meta| (meta.data, meta.trace_id))
    }
    pub fn update_material(
        &self,
        id: &str,
        input: &MaterialInput,
    ) -> Result<Material, MuseClientError> {
        self.put(&format!("/api/muse/materials/{id}"), input)
    }
    /// 同 update_material（PUT 全量），保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn update_material_with_trace(
        &self,
        id: &str,
        input: &MaterialInput,
    ) -> Result<(Material, Option<String>), MuseClientError> {
        self.put_envelope(&format!("/api/muse/materials/{id}"), input)
            .map(|meta| (meta.data, meta.trace_id))
    }
    pub fn delete_material(&self, id: &str) -> Result<DeleteResponse, MuseClientError> {
        self.delete(&format!("/api/muse/materials/{id}"))
    }
    /// 同 delete_material，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn delete_material_with_trace(
        &self,
        id: &str,
    ) -> Result<(DeleteResponse, Option<String>), MuseClientError> {
        self.delete_envelope(&format!("/api/muse/materials/{id}"))
            .map(|meta| (meta.data, meta.trace_id))
    }
    /// 批量导入自定义素材（V14）：逐条校验容错，同名跳过；计数与失败明细见 MaterialImportResult。
    pub fn import_materials(
        &self,
        payload: &MaterialImportPayload,
    ) -> Result<MaterialImportResult, MuseClientError> {
        self.post("/api/muse/materials/import", payload)
    }
    /// 导出当前用户自定义素材（V14，含停用）；category 传 None 或空串 = 全部分类。
    pub fn export_materials(
        &self,
        category: Option<&str>,
    ) -> Result<MaterialExport, MuseClientError> {
        let url = match category {
            Some(value) if !value.is_empty() => format!(
                "/api/muse/materials/export?category={}",
                url_component(value)
            ),
            _ => "/api/muse/materials/export".to_string(),
        };
        self.get(&url)
    }
    pub fn update_history(
        &self,
        id: &str,
        patch: &HistoryPatch,
    ) -> Result<DrawResponse, MuseClientError> {
        self.patch(&format!("/api/muse/draws/{id}"), patch)
    }
    /// 同 update_history，保留信封元数据（traceId）；CLI json 完整信封输出用。
    pub fn update_history_with_trace(
        &self,
        id: &str,
        patch: &HistoryPatch,
    ) -> Result<(DrawResponse, Option<String>), MuseClientError> {
        self.patch_envelope(&format!("/api/muse/draws/{id}"), patch)
            .map(|meta| (meta.data, meta.trace_id))
    }
    pub fn delete_history(&self, id: &str) -> Result<DeleteResponse, MuseClientError> {
        self.delete(&format!("/api/muse/draws/{id}"))
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, MuseClientError> {
        self.send(self.http.request(Method::GET, self.url(path)), None::<&()>)
    }
    fn get_envelope<T: DeserializeOwned>(&self, path: &str) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(self.http.request(Method::GET, self.url(path)), None::<&()>)
    }
    fn post<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, MuseClientError> {
        self.send(self.http.request(Method::POST, self.url(path)), Some(body))
    }
    /// 与 post 相同，但保留信封元数据（traceId）；CLI 完整信封输出用。
    fn post_envelope<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(self.http.request(Method::POST, self.url(path)), Some(body))
    }
    fn post_body_envelope<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(self.http.request(Method::POST, self.url(path)), Some(body))
    }
    fn post_empty<T: DeserializeOwned>(&self, path: &str) -> Result<T, MuseClientError> {
        self.send(self.http.request(Method::POST, self.url(path)), None::<&()>)
    }
    fn post_empty_envelope<T: DeserializeOwned>(&self, path: &str) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(self.http.request(Method::POST, self.url(path)), None::<&()>)
    }
    fn put<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, MuseClientError> {
        self.send(self.http.request(Method::PUT, self.url(path)), Some(body))
    }
    fn put_envelope<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(self.http.request(Method::PUT, self.url(path)), Some(body))
    }
    fn patch<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, MuseClientError> {
        self.send(self.http.request(Method::PATCH, self.url(path)), Some(body))
    }
    fn patch_envelope<T: DeserializeOwned, B: Serialize>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(self.http.request(Method::PATCH, self.url(path)), Some(body))
    }
    fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, MuseClientError> {
        self.send(
            self.http.request(Method::DELETE, self.url(path)),
            None::<&()>,
        )
    }
    fn delete_envelope<T: DeserializeOwned>(&self, path: &str) -> Result<EnvelopeData<T>, MuseClientError> {
        self.send_envelope(
            self.http.request(Method::DELETE, self.url(path)),
            None::<&()>,
        )
    }
    fn send<T: DeserializeOwned, B: Serialize>(
        &self,
        builder: RequestBuilder,
        body: Option<&B>,
    ) -> Result<T, MuseClientError> {
        self.send_envelope(builder, body).map(|meta| meta.data)
    }

    fn send_envelope<T: DeserializeOwned, B: Serialize>(
        &self,
        builder: RequestBuilder,
        body: Option<&B>,
    ) -> Result<EnvelopeData<T>, MuseClientError> {
        let builder = builder.header(
            reqwest::header::AUTHORIZATION,
            format!("Bearer {}", self.token),
        );
        let builder = match body {
            Some(value) => builder.json(value),
            None => builder,
        };
        let response = builder.send()?;
        let status = response.status();
        let bytes = response.bytes()?;
        self.decode_envelope(status, &bytes)
    }
    fn decode_envelope<T: DeserializeOwned>(
        &self,
        status: StatusCode,
        bytes: &[u8],
    ) -> Result<EnvelopeData<T>, MuseClientError> {
        match serde_json::from_slice::<Envelope<T>>(bytes) {
            Ok(parsed) => {
                let trace_id = parsed.trace_id;
                if !status.is_success() || parsed.code != 0 {
                    return Err(MuseClientError::Api {
                        code: parsed.code,
                        message: parsed.message,
                        trace_id,
                    });
                }
                let data = parsed.data.ok_or_else(|| MuseClientError::Api {
                    code: -1,
                    message: "响应缺少 data".into(),
                    trace_id: trace_id.clone(),
                })?;
                Ok(EnvelopeData { data, trace_id })
            }
            Err(failure) => {
                // 非 2xx 且响应体不是标准信封（如代理/网关错误页）时，用 HTTP 状态给出可读错误，而非解析报错
                if status.is_success() {
                    Err(MuseClientError::Json(failure))
                } else {
                    Err(MuseClientError::Api {
                        code: status.as_u16() as i64,
                        message: format!(
                            "服务返回异常（HTTP {}），响应体无法按协议解析",
                            status.as_u16()
                        ),
                        trace_id: None,
                    })
                }
            }
        }
    }
    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }
}

#[derive(Debug, Deserialize)]
struct Envelope<T> {
    code: i64,
    message: String,
    data: Option<T>,
    #[serde(rename = "traceId", default)]
    trace_id: Option<String>,
}

/// 信封解析产物：业务数据 + traceId（诊断关联键，契约 Envelope 必填字段）。
struct EnvelopeData<T> {
    data: T,
    trace_id: Option<String>,
}

fn url_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

/// 词条分页查询串（V12）：size=0 取服务端设置默认；sort 白名单由服务端校验。
fn materials_query(
    category: Option<&str>,
    keyword: Option<&str>,
    status: Option<&str>,
    sort: &str,
    page: u32,
    size: u32,
) -> String {
    let mut query: Vec<String> = Vec::new();
    if let Some(category) = category.filter(|value| !value.is_empty()) {
        query.push(format!("category={}", url_component(category)));
    }
    if let Some(keyword) = keyword.filter(|value| !value.is_empty()) {
        query.push(format!("q={}", url_component(keyword)));
    }
    if let Some(status) = status.filter(|value| !value.is_empty()) {
        query.push(format!("status={}", url_component(status)));
    }
    query.push(format!("sort={}", url_component(sort)));
    query.push(format!("page={}", page.max(1)));
    query.push(format!("size={}", size));
    format!("/api/muse/materials?{}", query.join("&"))
}

/// 抽卡历史查询串：limit 夹取 1..100（与服务端一致），favoriteOnly 过滤收藏。
fn history_query(limit: u32, favorite_only: bool) -> String {
    format!(
        "/api/muse/draws?limit={}&favoriteOnly={}",
        limit.clamp(1, 100),
        favorite_only
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use muse_core::OutputFormat;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn sends_seed_and_decodes_reproducible_draw_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0_u8; 8192];
            let size = stream.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..size]);
            assert!(request.contains("\"seed\":42"));
            let body = r#"{"code":0,"message":"ok","data":{"id":"d1","groups":[],"format":"json","content":"{}","warnings":[],"createdAt":null,"seed":42},"traceId":"t1"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let client = MuseClient::new(format!("http://127.0.0.1:{port}/"), "token").unwrap();
        let response = client
            .draw(&DrawRequest {
                categories: vec!["character".into()],
                tags: Vec::new(),
                count: 1,
                format: OutputFormat::Json,
                online: false,
                query: None,
                seed: Some(42),
                purpose_id: None,
                preference_ids: None,
                combo_id: None,
            })
            .unwrap();
        assert_eq!(response.seed, 42);
        assert_eq!(response.id, "d1");
        handle.join().unwrap();
    }

    #[test]
    fn patches_favorite_only_and_keeps_note_out_of_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0_u8; 8192];
            let size = stream.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..size]);
            assert!(request.contains("PATCH /api/muse/draws/d1"));
            assert!(request.contains("\"favorite\":true"));
            assert!(!request.contains("\"note\""));
            let body = r#"{"code":0,"message":"ok","data":{"id":"d1","groups":[],"format":"json","content":"{}","warnings":[],"createdAt":null,"seed":7,"favorite":true,"note":"旧备注","algorithm":"java-random-v1","catalogFingerprint":"f"},"traceId":"t1"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let client = MuseClient::new(format!("http://127.0.0.1:{port}"), "token").unwrap();
        let updated = client
            .update_history(
                "d1",
                &HistoryPatch {
                    favorite: Some(true),
                    note: None,
                },
            )
            .unwrap();
        assert!(updated.favorite);
        assert_eq!(updated.note.as_deref(), Some("旧备注"));
        handle.join().unwrap();
    }

    #[test]
    fn decodes_bootstrap_categories_and_settings() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0_u8; 8192];
            let _ = stream.read(&mut buffer).unwrap();
            let body = r#"{"code":0,"message":"ok","data":{"categories":[
                {"id":"character","label":"虚构人物","description":"原型","icon":"🎭","query":"虚构人物","cachedCount":21,"builtinCount":20}],
                "settings":{"draw.count.max":20,"draw.categories.max":8}},"traceId":"t1"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let client = MuseClient::new(format!("http://127.0.0.1:{port}"), "token").unwrap();
        let bootstrap = client.bootstrap().unwrap();
        assert_eq!(bootstrap.categories.len(), 1);
        assert_eq!(bootstrap.categories[0].label, "虚构人物");
        assert_eq!(bootstrap.categories[0].builtin_count, 20);
        assert_eq!(bootstrap.settings.get("draw.count.max"), Some(&20));
        assert_eq!(bootstrap.settings.get("draw.categories.max"), Some(&8));
        handle.join().unwrap();
    }

    #[test]
    fn draw_with_trace_returns_data_and_trace_id() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0_u8; 8192];
            let size = stream.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..size]);
            assert!(request.contains("\"seed\":42"));
            let body = r#"{"code":0,"message":"ok","data":{"id":"d1","groups":[],"format":"json","content":"{}","warnings":[],"createdAt":null,"seed":42},"traceId":"trace-draw-1"}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let client = MuseClient::new(format!("http://127.0.0.1:{port}"), "token").unwrap();
        let (response, trace_id) = client
            .draw_with_trace(&DrawRequest {
                categories: vec!["character".into()],
                tags: Vec::new(),
                count: 1,
                format: OutputFormat::Json,
                online: false,
                query: None,
                seed: Some(42),
                purpose_id: None,
                preference_ids: None,
                combo_id: None,
            })
            .unwrap();
        assert_eq!(response.id, "d1");
        assert_eq!(response.seed, 42);
        assert_eq!(trace_id.as_deref(), Some("trace-draw-1"));
        handle.join().unwrap();
    }

    #[test]
    fn maps_error_envelope_to_api_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0_u8; 8192];
            let size = stream.read(&mut buffer).unwrap();
            let request = String::from_utf8_lossy(&buffer[..size]);
            assert!(request.contains("GET /api/muse/categories"));
            let body = r#"{"code":401,"message":"缺少或无效的 Bearer Token","traceId":"t1"}"#;
            write!(stream, "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let client = MuseClient::new(format!("http://127.0.0.1:{port}"), "bad-token").unwrap();
        let error = client.categories().unwrap_err();
        match error {
            MuseClientError::Api {
                code,
                message,
                trace_id,
            } => {
                assert_eq!(code, 401);
                assert!(message.contains("Bearer Token"));
                assert_eq!(trace_id.as_deref(), Some("t1"));
            }
            other => panic!("expected Api error, got {other:?}"),
        }
        handle.join().unwrap();
    }

    #[test]
    fn maps_non_json_error_body_to_status_error() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buffer = vec![0_u8; 8192];
            let _ = stream.read(&mut buffer).unwrap();
            let body = "<html><body>502 Bad Gateway</body></html>";
            write!(stream, "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let client = MuseClient::new(format!("http://127.0.0.1:{port}"), "token").unwrap();
        let error = client.categories().unwrap_err();
        match error {
            MuseClientError::Api {
                code,
                message,
                trace_id,
            } => {
                assert_eq!(code, 502);
                assert!(message.contains("502"));
                assert_eq!(trace_id, None);
            }
            other => panic!("expected Api error, got {other:?}"),
        }
        handle.join().unwrap();
    }
}
