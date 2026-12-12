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

/**
 * 契约一致性回归（依据 contracts/muse-openapi.yaml）：
 * 正例——合法请求行为不变；反例——非法请求体必须 400（契约声明），不得回落成 500「服务端内部错误」；
 * 档案字段「可选，空视为不更新」必须保留原值（不得被 PUT 静默抹除）。
 */
class MuseContractConformanceTest {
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

    @Test void malformedTagBodyReturnsClientErrorNotServerError() throws Exception {
        // 正例：合法体仍 200。
        assertEquals(200, send("POST", "/api/muse/tags", "{\"name\":\"契约标签\"}", true).statusCode());
        // 反例：name 非字符串 / 空体 / 缺 name —— 契约声明非法入参为 400，不得是 500。
        assertEquals(400, send("POST", "/api/muse/tags", "{\"name\":123}", true).statusCode(), "name 非字符串必须 400");
        assertEquals(400, send("POST", "/api/muse/tags", "null", true).statusCode(), "空体必须 400");
        assertEquals(400, send("POST", "/api/muse/tags", "{}", true).statusCode(), "缺 name 必须 400");
    }

    @Test void malformedRefreshBodyReturnsClientErrorNotServerError() throws Exception {
        assertEquals(400, send("POST", "/api/muse/materials/refresh", "null", true).statusCode(), "空体必须 400");
    }

    @Test void archiveFieldsAreNotClearedWhenOmittedOnUpdate() throws Exception {
        JsonNode created = envelope(send("POST", "/api/muse/materials", """
                {"category":"character","name":"档案保留人","summary":"他的档案里写满了别人丢失的记忆，也写满了自己弄丢的那一段。","appearance":"灰发","personality":"寡言"}
                """, true));
        String materialId = created.get("id").asText();
        assertEquals("灰发", created.get("appearance").asText());

        // 契约 MaterialInput：档案字段「可选，空视为不更新」——只改名称不得抹掉档案。
        JsonNode updated = envelope(send("PUT", "/api/muse/materials/" + materialId, """
                {"category":"character","name":"档案保留人改","summary":"他的档案里写满了别人丢失的记忆，也写满了自己弄丢的那一段。"}
                """, true));
        assertEquals("档案保留人改", updated.get("name").asText());
        assertEquals("灰发", updated.get("appearance").asText(), "未提供的档案字段必须保留原值");
        assertEquals("寡言", updated.get("personality").asText(), "未提供的档案字段必须保留原值");

        // 反例：显式传空串同样视为不更新（不得静默清空）。
        JsonNode blanked = envelope(send("PUT", "/api/muse/materials/" + materialId, """
                {"category":"character","name":"档案保留人改","summary":"他的档案里写满了别人丢失的记忆，也写满了自己弄丢的那一段。","appearance":""}
                """, true));
        assertEquals("灰发", blanked.get("appearance").asText(), "空串视为不更新，不得清空档案");
    }

    private JsonNode envelope(HttpResponse<String> response) throws Exception {
        assertEquals(200, response.statusCode(), response.body());
        return json.readTree(response.body()).get("data");
    }

    private HttpResponse<String> send(String method, String path, String body, boolean auth) throws Exception {
        HttpRequest.Builder builder = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + server.port() + path));
        if (auth) builder.header("Authorization", "Bearer test-token");
        if (body != null) builder.header("Content-Type", "application/json").method(method, HttpRequest.BodyPublishers.ofString(body));
        else builder.method(method, HttpRequest.BodyPublishers.noBody());
        return client.send(builder.build(), HttpResponse.BodyHandlers.ofString(StandardCharsets.UTF_8));
    }
}