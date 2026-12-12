package com.hermitix.muse;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.service.MuseService;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;

import static org.junit.jupiter.api.Assertions.*;

class MuseHttpServerTest {
    private MuseH2DataAccess data;
    private MuseService service;
    private MuseHttpServer server;
    private final HttpClient client = HttpClient.newHttpClient();
    private final ObjectMapper json = new ObjectMapper();

    @BeforeEach void start() {
        data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        service = new MuseService(data);
        server = new MuseHttpServer("127.0.0.1", 0, service, "test-token", null, null, 2_000_000, 250L);
        server.start();
    }
    @AfterEach void stop() { server.close(); service.close(); data.close(); }

    @Test void servesIndependentHealthProtectedDrawAndHistoryApis() throws Exception {
        HttpResponse<String> health = send("GET", "/health", null, false);
        assertEquals(200, health.statusCode());
        assertTrue(health.body().contains("UP"));
        assertEquals(401, send("GET", "/api/muse/categories", null, false).statusCode());

        JsonNode categories = envelope(send("GET", "/api/muse/categories", null, true));
        assertEquals(12, categories.get("data").size());
        String body = """
                {"categories":["character","weapon"],"count":2,"format":"json","online":false,"seed":99}
                """;
        JsonNode first = envelope(send("POST", "/api/muse/draws", body, true));
        JsonNode second = envelope(send("POST", "/api/muse/draws", body, true));
        assertEquals(99, first.get("data").get("seed").asLong());
        assertEquals(2, first.get("data").get("groups").size());
        assertEquals(first.get("data").get("groups"), second.get("data").get("groups"));
        JsonNode history = envelope(send("GET", "/api/muse/draws?limit=10", null, true));
        assertEquals(2, history.get("data").size());
        assertEquals(400, send("POST", "/api/muse/draws", "{\"categories\":[\"plant\"],\"format\":\"yaml\"}", true).statusCode());
    }

    @Test void bootstrapExposesDatabaseCategoriesAndSettings() throws Exception {
        JsonNode bootstrap = envelope(send("GET", "/api/muse/bootstrap", null, true));
        JsonNode categories = bootstrap.get("data").get("categories");
        assertEquals(12, categories.size());
        assertEquals("character", categories.get(0).get("id").asText());
        JsonNode settings = bootstrap.get("data").get("settings");
        assertEquals(20, settings.get("draw.count.max").asInt());
        assertEquals(8, settings.get("draw.categories.max").asInt());
        assertEquals(2000000, settings.get("http.max.request.body").asInt());
        assertEquals(98, bootstrap.get("data").get("categoryFields").size(), "V11 档案字段定义：12 分类 + 2 哨行，各 7 字段");
        assertEquals(405, send("POST", "/api/muse/bootstrap", "{}", true).statusCode());
    }

    @Test void tagManagementEndpointsSupportCrudAndActionDispatch() throws Exception {
        // 标签列表（含种子标签）+ 创建 + 重复名拒绝。
        JsonNode listBefore = envelope(send("GET", "/api/muse/tags", null, true));
        assertTrue(listBefore.get("data").size() >= 12, "种子标签应随迁移灌入");
        JsonNode created = envelope(send("POST", "/api/muse/tags", "{\"name\":\"http-tag\"}", true));
        String tagId = created.get("data").get("id").asText();
        assertEquals("ACTIVE", created.get("data").get("status").asText());
        assertEquals(400, send("POST", "/api/muse/tags", "{\"name\":\"http-tag\"}", true).statusCode());
        // 改名（action=rename，name 为 query 参数）+ 合并（action=merge，targetId 为 query 参数）。
        JsonNode renamed = envelope(send("POST", "/api/muse/tags/" + tagId + "?action=rename&name=http-tag-new", "{}", true));
        assertEquals("http-tag-new", renamed.get("data").get("name").asText());
        JsonNode target = envelope(send("POST", "/api/muse/tags", "{\"name\":\"http-tag-target\"}", true));
        JsonNode merged = envelope(send("POST", "/api/muse/tags/" + tagId + "?action=merge&targetId=" + target.get("data").get("id").asText(), "{}", true));
        assertEquals("MERGED", merged.get("data").get("status").asText());
        // 停用 + 恢复（对仍 ACTIVE 的目标标签）；未知 action 明确拒绝；源标签合并后不可再操作。
        assertEquals(400, send("POST", "/api/muse/tags/" + tagId + "?action=disable", "{}", true).statusCode());
        String targetId = target.get("data").get("id").asText();
        assertEquals("DISABLED", envelope(send("POST", "/api/muse/tags/" + targetId + "?action=disable", "{}", true))
                .get("data").get("status").asText());
        assertEquals("ACTIVE", envelope(send("POST", "/api/muse/tags/" + targetId + "?action=restore", "{}", true))
                .get("data").get("status").asText());
        assertEquals(400, send("POST", "/api/muse/tags/" + targetId + "?action=unknown", "{}", true).statusCode());
    }

    @Test void customMaterialAndHistoryManagementApis() throws Exception {
        JsonNode created = envelope(send("POST", "/api/muse/materials", """
                {"category":"character","name":"雾港修表匠","summary":"他能修复被时间损坏的机械，但会失去一段自己的记忆。","tags":["自定义","港口"]}
                """, true));
        String materialId = created.get("data").get("id").asText();
        assertEquals("custom", created.get("data").get("source").asText());
        JsonNode updated = envelope(send("PUT", "/api/muse/materials/" + materialId, """
                {"category":"character","name":"雾港钟表匠","summary":"他修理被时间损坏的机械，并在修理后失去一段记忆。","tags":["自定义","修改"]}
                """, true));
        assertEquals("雾港钟表匠", updated.get("data").get("name").asText());
        // V6 词条池中包含其他「钟表匠」维度词条，断言按 id 精确命中本次新建条目。
        JsonNode search = envelope(send("GET", "/api/muse/materials?category=character&q=钟表匠", null, true));
        assertTrue(search.get("data").get("items").size() >= 1);
        assertTrue(java.util.stream.StreamSupport.stream(search.get("data").get("items").spliterator(), false)
                .anyMatch(node -> materialId.equals(node.get("id").asText())), "检索须包含本次新建自定义素材");

        JsonNode draw = envelope(send("POST", "/api/muse/draws", "{\"categories\":[\"event\"],\"count\":1,\"seed\":88}", true));
        String drawId = draw.get("data").get("id").asText();
        JsonNode favorite = envelope(send("PATCH", "/api/muse/draws/" + drawId,
                "{\"favorite\":true,\"note\":\"保留\"}", true));
        assertTrue(favorite.get("data").get("favorite").asBoolean());
        assertEquals(1, envelope(send("GET", "/api/muse/draws?favoriteOnly=true", null, true)).get("data").size());
        envelope(send("DELETE", "/api/muse/materials/" + materialId, null, true));
        envelope(send("DELETE", "/api/muse/draws/" + drawId, null, true));
        assertTrue(java.util.stream.StreamSupport.stream(
                        envelope(send("GET", "/api/muse/materials?category=character&q=钟表匠", null, true))
                                .get("data").get("items").spliterator(), false)
                .noneMatch(node -> materialId.equals(node.get("id").asText())), "删除后检索不得再包含该自定义素材");
        assertEquals(0, envelope(send("GET", "/api/muse/draws", null, true)).get("data").size());
    }

    @Test void materialStatusTogglePaginationAndFilters() throws Exception {
        JsonNode created = envelope(send("POST", "/api/muse/materials", """
                {"category":"character","name":"停用开关词条","summary":"这条自定义词条用于验证停用与分页检索在 HTTP 层的完整链路。"}
                """, true));
        String id = created.get("data").get("id").asText();
        assertEquals("ENABLED", created.get("data").get("status").asText(), "新建词条默认启用");
        JsonNode page = envelope(send("GET", "/api/muse/materials?category=character&q=停用开关&page=1&size=1", null, true));
        assertEquals(1, page.get("data").get("items").size(), "size=1 时当前页至多 1 条");
        assertTrue(page.get("data").get("total").asLong() >= 1, "总数独立于分页");
        assertEquals(1, page.get("data").get("page").asInt());
        assertEquals(400, send("GET", "/api/muse/materials?status=UNKNOWN", null, true).statusCode(), "状态筛选白名单");
        assertEquals(400, send("GET", "/api/muse/materials?sort=unknown", null, true).statusCode(), "排序白名单");
        assertEquals("DISABLED", envelope(send("POST", "/api/muse/materials/" + id + "?action=disable", "{}", true))
                .get("data").get("status").asText());
        assertEquals("DISABLED", envelope(send("POST", "/api/muse/materials/" + id + "?action=disable", "{}", true))
                .get("data").get("status").asText(), "同态切换幂等");
        assertTrue(java.util.stream.StreamSupport.stream(envelope(
                        send("GET", "/api/muse/materials?q=停用开关&status=DISABLED", null, true))
                        .get("data").get("items").spliterator(), false)
                .anyMatch(node -> id.equals(node.get("id").asText())), "停用词条管理端仍可检索");
        assertTrue(java.util.stream.StreamSupport.stream(envelope(
                        send("GET", "/api/muse/materials?q=停用开关&status=ENABLED", null, true))
                        .get("data").get("items").spliterator(), false)
                .noneMatch(node -> id.equals(node.get("id").asText())), "启用过滤不含停用词条");
        assertEquals(400, send("POST", "/api/muse/materials/" + id + "?action=unknown", "{}", true).statusCode());
        assertEquals(404, send("POST", "/api/muse/materials/a/b?action=disable", "{}", true).statusCode());
        assertEquals("ENABLED", envelope(send("POST", "/api/muse/materials/" + id + "?action=enable", "{}", true))
                .get("data").get("status").asText());
        envelope(send("DELETE", "/api/muse/materials/" + id, null, true));
    }

    @Test void refreshExactPathDispatchesBeforeIdPrefixBranch() throws Exception {
        // 回归（musectl S2 冒烟发现）：POST /materials/refresh 曾被排在 materials/ 前缀分支之后，
        // 被单段 ID 解析吞掉报「词条操作仅支持 enable 或 disable」；精确路径必须优先于前缀分支判定。
        // 联网失败路径由服务端降级为 warning（refreshOne 捕获 RuntimeException），本断言与网络可达性无关。
        JsonNode node = envelope(send("POST", "/api/muse/materials/refresh",
                "{\"categories\":[\"plant\"],\"limit\":1}", true));
        assertTrue(node.get("data").has("refreshedCount"), "refresh 精确路径必须命中补全分支");
        assertTrue(node.get("data").has("categories"), "refresh 响应含分类明细");
        assertEquals("plant", node.get("data").get("categories").get(0).get("category").asText());
    }

    @Test void knownPathsRejectUnsupportedMethodsAndUnknownPathsReturn404() throws Exception {
        assertEquals(401, send("DELETE", "/api/muse/categories", null, false).statusCode(), "鉴权先于方法检查");
        assertEquals(405, send("DELETE", "/api/muse/categories", null, true).statusCode());
        assertEquals(405, send("PUT", "/api/muse/draws", "{}", true).statusCode());
        assertEquals(405, send("POST", "/api/muse/draws/some-id", "{}", true).statusCode());
        assertEquals(405, send("DELETE", "/api/muse/materials/refresh", null, true).statusCode());
        assertEquals(405, send("POST", "/api/muse/preferences/pref-1", "{}", true).statusCode(), "偏好资源级仅 PUT/DELETE");
        assertEquals(404, send("GET", "/api/muse/unknown", null, true).statusCode());
    }

    @Test void preferenceCrudAndDrawIntegrationApis() throws Exception {
        // 目的前置：项目 + 目的 + 两个词条
        String projectId = envelope(send("POST", "/api/muse/projects", "{\"name\":\"偏好项目\"}", true))
                .get("data").get("id").asText();
        JsonNode materials = envelope(send("GET", "/api/muse/materials?category=character&page=1&size=5", null, true));
        String first = materials.get("data").get("items").get(0).get("id").asText();
        String second = materials.get("data").get("items").get(1).get("id").asText();
        String purposeId = envelope(send("POST", "/api/muse/purposes", """
                {"projectId":"%s","name":"偏好目的","enabled":true,"materialIds":["%s","%s"]}
                """.formatted(projectId, first, second), true)).get("data").get("id").asText();
        // 创建白名单偏好
        JsonNode created = envelope(send("POST", "/api/muse/preferences", """
                {"purposeId":"%s","name":"HTTP白名单","scope":"category","category":"character",
                 "mode":"whitelist","selector":{"entryIds":["%s"]},"params":{"strict":true}}
                """.formatted(purposeId, first), true));
        String prefId = created.get("data").get("id").asText();
        assertEquals("whitelist", created.get("data").get("mode").asText());
        assertEquals(first, created.get("data").get("selector").get("entryIds").get(0).asText());
        // 列表
        assertEquals(1, envelope(send("GET", "/api/muse/preferences", null, true)).get("data").size());
        // 更新（停用）
        assertEquals(false, envelope(send("PUT", "/api/muse/preferences/" + prefId, """
                {"purposeId":"%s","name":"HTTP白名单","scope":"category","category":"character",
                 "mode":"whitelist","selector":{"entryIds":["%s"]},"params":{"strict":true},"enabled":false}
                """.formatted(purposeId, first), true)).get("data").get("enabled").asBoolean());
        // 停用偏好不参与抽卡：按目的抽卡不触发白名单约束
        JsonNode draw = envelope(send("POST", "/api/muse/draws",
                "{\"purposeId\":\"%s\",\"count\":2,\"seed\":21}".formatted(purposeId), true));
        assertEquals(2, draw.get("data").get("groups").size());
        assertEquals(0, draw.get("data").get("appliedPreferences").size());
        // 删除
        assertEquals(prefId, envelope(send("DELETE", "/api/muse/preferences/" + prefId, null, true))
                .get("data").get("id").asText());
        assertEquals(0, envelope(send("GET", "/api/muse/preferences", null, true)).get("data").size());
        // 校验失败 → 400：选择器为空
        assertEquals(400, send("POST", "/api/muse/preferences", """
                {"purposeId":"%s","name":"空选择器","scope":"global","mode":"weight",
                 "selector":{"entryIds":[]},"params":{"boost":2.0}}
                """.formatted(purposeId), true).statusCode());
        // 目的通道与 categories 互斥仍成立
        assertEquals(400, send("POST", "/api/muse/draws",
                "{\"purposeId\":\"%s\",\"categories\":[\"plant\"],\"count\":1}".formatted(purposeId), true).statusCode());
    }

    @Test void malformedDrawPathSegmentsReturn404BeforeServiceLayer() throws Exception {
        assertEquals(404, send("GET", "/api/muse/draws/", null, true).statusCode(), "空白 ID 不应进入服务层");
        assertEquals(404, send("GET", "/api/muse/draws/a/b", null, true).statusCode(), "多段 ID 一律 404");
        assertEquals(404, send("PATCH", "/api/muse/draws/a/b", "{\"favorite\":true}", true).statusCode(), "PATCH 与 GET 的 404 语义一致");
        assertEquals(404, send("DELETE", "/api/muse/draws/a/b", null, true).statusCode());
        assertEquals(404, send("DELETE", "/api/muse/materials/a/b", null, true).statusCode());
    }

    @Test void rejectsOversizedRequestBodyWithClientError() throws Exception {
        String body = "{\"categories\":[\"character\"],\"pad\":\"" + "x".repeat(2_100_000) + "\"}";
        HttpResponse<String> response = send("POST", "/api/muse/draws", body, true);
        assertEquals(413, response.statusCode());
        assertTrue(response.body().contains("请求体过大"), "实际响应体: " + response.body());
        assertTrue(json.readTree(response.body()).has("traceId"));
    }

    @Test void rejectsOversizedChunkedBodyWithEnvelopedClientError() throws Exception {
        String raw;
        try (java.net.Socket socket = new java.net.Socket("127.0.0.1", server.port())) {
            socket.setSoTimeout(4000);
            var out = socket.getOutputStream();
            out.write(("POST /api/muse/draws HTTP/1.1\r\nHost: 127.0.0.1\r\n"
                    + "Authorization: Bearer test-token\r\nContent-Type: application/json\r\n"
                    + "Transfer-Encoding: chunked\r\n\r\n").getBytes(StandardCharsets.UTF_8));
            out.flush();
            byte[] chunk = new byte[2_100_000];
            java.util.Arrays.fill(chunk, (byte) 'x');
            // 服务端在**累积体长超限**时立即回 413 并关闭连接（尽早拒绝超大请求，不再继续收流量）——
            // 这会让「先把整个 body 写完再读响应」的客户端在写阶段收到连接重置，**读不到 413**。
            // 那是协议层的固有竞态，不是服务端缺陷：HTTP 允许服务端在请求体未发完时提前拒绝，
            // 客户端应能并发读写。旧写法单线程先写后读 ⇒ 本用例在时序不同的机器上会偶发失败
            // （本机常过，干净克隆复验时暴露）。现改为：写线程负责发 body 并忽略预期的重置，
            // 主线程同时读响应 —— 断言意图不变（客户端能拿到带信封的 413），但不再有竞态。
            var writerFailure = new java.util.concurrent.atomic.AtomicReference<Throwable>();
            var writer = new Thread(() -> {
                try {
                    out.write(Integer.toHexString(chunk.length).getBytes(StandardCharsets.UTF_8));
                    out.write("\r\n".getBytes(StandardCharsets.UTF_8));
                    out.write(chunk);
                    out.write("\r\n0\r\n\r\n".getBytes(StandardCharsets.UTF_8));
                    out.flush();
                } catch (java.io.IOException expected) {
                    // 服务端已回 413 并关闭连接 ⇒ 写被中断属预期。
                    writerFailure.set(expected);
                }
            }, "chunked-body-writer");
            writer.setDaemon(true);
            writer.start();
            var buffer = new java.io.ByteArrayOutputStream();
            var in = socket.getInputStream();
            int b;
            while ((b = in.read()) != -1) buffer.write(b);
            writer.join(4000);
            raw = buffer.toString(StandardCharsets.UTF_8);
        }
        assertTrue(raw.startsWith("HTTP/1.1 413"), "实际响应: " + raw);
        assertTrue(raw.contains("请求体过大"), "实际响应: " + raw);
        assertTrue(raw.contains("X-Trace-Id"), "实际响应: " + raw);
    }

    /**
     * 词条批量导入导出的 HTTP 层（V14）：服务层已有 MaterialImportExportTest，但 HTTP 路由层
     * 此前无单测——而历史上 /api/muse/materials/refresh 正是被 /api/muse/materials/{id} 的单段
     * ID 分支吞掉、只能靠冒烟发现。这里把两个端点的路由、序列化与错误码钉在单测里。
     */
    @Test void materialImportAndExportEndpointsRoundTripThroughHttp() throws Exception {
        String importBody = """
                {"items":[
                  {"category":"event","name":"HTTP 导入词条","summary":"通过 HTTP 批量导入的自定义词条，用于验证导入端点的路由与计数。","tags":["导入","HTTP"]},
                  {"category":"event","name":"HTTP 导入词条","summary":"与首条完全同名的词条，字段本身合法，应被跳过而不是重复写入数据库。","tags":[]},
                  {"category":"no-such-category","name":"非法分类词条","summary":"分类不存在应单条失败且不阻断整批导入流程。","tags":[]}
                ]}
                """;
        JsonNode imported = envelope(send("POST", "/api/muse/materials/import", importBody, true)).get("data");
        String dump = "实际导入响应: " + imported;
        assertEquals(3, imported.get("total").asInt(), "导入端点必须返回整批条数。" + dump);
        assertEquals(1, imported.get("imported").asInt(), "只有一条合法且不同名的词条应被写入。" + dump);
        assertEquals(1, imported.get("skipped").asInt(), "同名词条应被跳过。" + dump);
        assertEquals(1, imported.get("failed").asInt(), "非法分类应计为单条失败。" + dump);
        assertTrue(imported.get("errors").get(0).get("reason").asText().contains("分类"), "失败原因应指向分类。" + dump);

        JsonNode exported = envelope(send("GET", "/api/muse/materials/export", null, true)).get("data");
        assertEquals("hermitix-muse-materials", exported.get("kind").asText());
        assertEquals(1, exported.get("count").asInt(), "导出仅含自有自定义词条");
        assertEquals("HTTP 导入词条", exported.get("items").get(0).get("name").asText());

        // 分类过滤：导出 event 分类命中刚才导入的那一条
        assertEquals(1, envelope(send("GET", "/api/muse/materials/export?category=event", null, true)).get("data").get("count").asInt());
        // 非法分类 → 400（带信封的错误）
        assertEquals(400, send("GET", "/api/muse/materials/export?category=no-such-category", null, true).statusCode());
        // 空 items → 400（参数校验在 HTTP 层同样生效）
        assertEquals(400, send("POST", "/api/muse/materials/import", "{\"items\":[]}", true).statusCode());
        // 方法不允许：import 只接受 POST、export 只接受 GET
        assertEquals(405, send("GET", "/api/muse/materials/import", null, true).statusCode());
        assertEquals(405, send("POST", "/api/muse/materials/export", "{}", true).statusCode());
        // 未鉴权 → 401（两个端点都在 /api/muse/ 保护范围内）
        assertEquals(401, send("GET", "/api/muse/materials/export", null, false).statusCode());
        assertEquals(401, send("POST", "/api/muse/materials/import", importBody, false).statusCode());
    }

    @Test void materialCorpusSizeIsStable() throws Exception {
        // 数据就绪（G2）的可复核锚点：全新 H2 库（迁移 V1..V16 + 词条回退补足）里语料的**权威条数**。
        // README 与《数据卡》都声明了 2438，此前却**没有任何自动化验证过它**——只有文档互证。
        // 这里把实测值固化成断言：语料变动（增删预埋、改回退策略）若未同步更新说明，门禁 java-tests 步即失败。
        // 实测（2026-12-10，全新库）：总数 2438；11 类各 200、historical-figure 238（11*200 + 238 = 2438）。
        JsonNode page = envelope(send("GET", "/api/muse/materials?page=1&size=1", null, true));
        assertEquals(2438L, page.get("data").get("total").asLong(),
                "语料总数变更必须同步更新 README、《数据卡》与本断言");
        JsonNode categories = envelope(send("GET", "/api/muse/bootstrap", null, true)).get("data").get("categories");
        assertEquals(12, categories.size(), "分类数固定 12");
        for (JsonNode category : categories) {
            String id = category.get("id").asText();
            long perCategory = envelope(send("GET", "/api/muse/materials?category=" + id + "&page=1&size=1", null, true))
                    .get("data").get("total").asLong();
            long expected = "historical-figure".equals(id) ? 238L : 200L;
            assertEquals(expected, perCategory, "分类 " + id + " 的语料条数变更必须同步更新 README、《数据卡》与本断言");
        }
    }

    @Test void servesWebUiIndexWithoutToken() throws Exception {
        // 网页版 M1：/ui 免 Bearer（浏览器首屏），返回 text/html 且内容来自 classpath webui/index.html。
        HttpResponse<String> page = send("GET", "/ui", null, false);
        assertEquals(200, page.statusCode());
        assertTrue(page.headers().firstValue("content-type").orElse("").startsWith("text/html"),
                "静态页 Content-Type 应为 text/html：" + page.headers());
        assertTrue(page.body().contains("Hermitix Muse"), "index.html 应包含标题，实际：" + page.body().substring(0, Math.min(200, page.body().length())));
    }

    @Test void rejectsWebUiTraversalAndUnknownFiles() throws Exception {
        // 反例：路径穿越（%2e%2e 解码后为 ..，被白名单拒）· 不存在文件 · 白名单外字符，一律 404 且不泄露信封。
        assertEquals(404, send("GET", "/ui/%2e%2e/%2e%2e/secret", null, false).statusCode(), "穿越必须 404");
        assertEquals(404, send("GET", "/ui/nope.js", null, false).statusCode(), "不存在文件必须 404");
        assertEquals(404, send("GET", "/ui/a%20b.html", null, false).statusCode(), "白名单外字符必须 404");
    }

    @Test void webLoginExchangesCredentialsForApiToken() throws Exception {
        // 正例：配置了凭据的服务器，正确用户名+密码换回 API Bearer Token（凭据为测试专用随机值，非部署默认值）。
        try (MuseHttpServer loginServer = new MuseHttpServer("127.0.0.1", 0, service, "test-token", "web-tester", "web-test-pass-9f3", 2_000_000, 250L).start()) {
            HttpRequest request = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + loginServer.port() + "/api/web/login"))
                    .header("Content-Type", "application/json")
                    .POST(HttpRequest.BodyPublishers.ofString("{\"username\":\"web-tester\",\"password\":\"web-test-pass-9f3\"}", StandardCharsets.UTF_8)).build();
            HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
            assertEquals(200, response.statusCode(), response.body());
            JsonNode data = json.readTree(response.body()).get("data");
            assertEquals("test-token", data.get("token").asText(), "登录应换回 API Bearer Token");
            assertEquals("web-tester", data.get("username").asText());
        }
    }

    @Test void webLoginRejectsWrongPasswordAndUnconfiguredServer() throws Exception {
        // 反例①：配置了凭据但密码错误 → 401（文案不区分用户名/密码错误）。
        try (MuseHttpServer loginServer = new MuseHttpServer("127.0.0.1", 0, service, "test-token", "web-tester", "web-test-pass-9f3", 2_000_000, 250L).start()) {
            HttpRequest request = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + loginServer.port() + "/api/web/login"))
                    .header("Content-Type", "application/json")
                    .POST(HttpRequest.BodyPublishers.ofString("{\"username\":\"web-tester\",\"password\":\"wrong-pass\"}", StandardCharsets.UTF_8)).build();
            HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
            assertEquals(401, response.statusCode());
            assertTrue(response.body().contains("用户名或密码不正确"), response.body());
        }
        // 反例②：未配置凭据（@BeforeEach 的 server）→ 503 且文案指向环境变量（不得暗示缺什么默认值）。
        HttpResponse<String> unconfigured = send("POST", "/api/web/login", "{\"username\":\"a\",\"password\":\"b\"}", false);
        assertEquals(503, unconfigured.statusCode());
        assertTrue(unconfigured.body().contains("MUSE_WEB_USERNAME"), unconfigured.body());
    }

    @Test void webLoginRequiresBothFields() throws Exception {
        // 反例③：已配置凭据的服务器上缺 password 字段 → 400（非法入参，契约口径）。
        // 注：未配置凭据时 503（功能未启用）优先于 400 —— 功能关闭时一切请求都应得到配置指引。
        try (MuseHttpServer loginServer = new MuseHttpServer("127.0.0.1", 0, service, "test-token", "web-tester", "web-test-pass-9f3", 2_000_000, 250L).start()) {
            HttpRequest request = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + loginServer.port() + "/api/web/login"))
                    .header("Content-Type", "application/json")
                    .POST(HttpRequest.BodyPublishers.ofString("{\"username\":\"tester\"}", StandardCharsets.UTF_8)).build();
            HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
            assertEquals(400, response.statusCode());
            assertTrue(response.body().contains("username"), response.body());
        }
    }

    private JsonNode envelope(HttpResponse<String> response) throws Exception {
        assertEquals(200, response.statusCode(), response.body());
        JsonNode root = json.readTree(response.body());
        assertEquals(0, root.get("code").asInt());
        assertNotNull(root.get("traceId").asText());
        return root;
    }
    private HttpResponse<String> send(String method, String path, String body, boolean auth) throws Exception {
        HttpRequest.Builder builder = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + server.port() + path));
        if (auth) builder.header("Authorization", "Bearer test-token");
        if (body != null) builder.header("Content-Type", "application/json").method(method, HttpRequest.BodyPublishers.ofString(body));
        else builder.method(method, HttpRequest.BodyPublishers.noBody());
        return client.send(builder.build(), HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
    }
}
