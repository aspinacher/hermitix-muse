package com.hermitix.muse;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseMaterialImportPayload;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.model.MuseMaterialQuery;
import com.hermitix.muse.model.MusePreferenceInput;
import com.hermitix.muse.model.MusePurposeInput;
import com.hermitix.muse.model.MuseProjectInput;
import com.hermitix.muse.service.MuseService;
import io.netty.bootstrap.ServerBootstrap;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.ChannelOption;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.SocketChannel;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import io.netty.handler.codec.http.DefaultFullHttpResponse;
import io.netty.handler.codec.http.FullHttpRequest;
import io.netty.handler.codec.http.FullHttpResponse;
import io.netty.handler.codec.http.HttpContent;
import io.netty.handler.codec.http.HttpHeaderNames;
import io.netty.handler.codec.http.HttpObjectAggregator;
import io.netty.handler.codec.http.HttpRequest;
import io.netty.handler.codec.http.HttpResponseStatus;
import io.netty.handler.codec.http.HttpServerCodec;
import io.netty.handler.codec.http.HttpUtil;
import io.netty.handler.codec.http.HttpVersion;
import io.netty.handler.codec.http.QueryStringDecoder;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

public final class MuseHttpServer implements AutoCloseable {
    private static final Logger LOG = LoggerFactory.getLogger(MuseHttpServer.class);
    /** 精确路径方法白名单（Map.of 上限 10 对，12 条路径用 ofEntries）。materials/import、materials/export 为精确路径（V14），优先于 materials/ 前缀分支判定。 */
    private static final Map<String, Set<String>> EXACT_API_METHODS = Map.ofEntries(
            Map.entry("/api/muse/categories", Set.of("GET")),
            Map.entry("/api/muse/bootstrap", Set.of("GET")),
            Map.entry("/api/muse/materials", Set.of("GET", "POST")),
            Map.entry("/api/muse/materials/refresh", Set.of("POST")),
            Map.entry("/api/muse/materials/import", Set.of("POST")),
            Map.entry("/api/muse/materials/export", Set.of("GET")),
            Map.entry("/api/muse/draws", Set.of("GET", "POST")),
            Map.entry("/api/muse/purposes", Set.of("GET", "POST")),
            Map.entry("/api/muse/preferences", Set.of("GET", "POST")),
            Map.entry("/api/muse/tags", Set.of("GET", "POST")),
            Map.entry("/api/muse/projects", Set.of("GET", "POST")));
    private final String host;
    private final int requestedPort;
    private final MuseService service;
    private final String apiToken;
    /** 网页登录凭据（M2）：来自环境 MUSE_WEB_USERNAME / MUSE_WEB_PASSWORD；null = 未配置（/api/web/login 返回 503）。 */
    private final String webUsername;
    private final String webPassword;
    /** 请求体上限（字节），启动时从 muse_setting 读取；修改后需重启进程生效。 */
    private final int maxRequestBodyBytes;
    private final ObjectMapper json;
    private final ExecutorService apiExecutor = Executors.newVirtualThreadPerTaskExecutor();
    private NioEventLoopGroup boss;
    private NioEventLoopGroup workers;
    private Channel channel;

    public MuseHttpServer(String host, int port, MuseService service, String apiToken, String webUsername, String webPassword,
                          int maxRequestBodyBytes, long rejectCloseGraceMillis) {
        this.host = host;
        this.requestedPort = port;
        this.service = service;
        this.apiToken = apiToken;
        this.webUsername = (webUsername == null || webUsername.isBlank()) ? null : webUsername;
        this.webPassword = (webPassword == null || webPassword.isBlank()) ? null : webPassword;
        this.maxRequestBodyBytes = maxRequestBodyBytes;
        this.rejectCloseGraceMillis = Math.max(0L, rejectCloseGraceMillis);
        this.json = new ObjectMapper().registerModule(new JavaTimeModule()).disable(SerializationFeature.WRITE_DATES_AS_TIMESTAMPS);
    }

    public synchronized MuseHttpServer start() {
        if (channel != null) return this;
        boss = new NioEventLoopGroup(1);
        workers = new NioEventLoopGroup(2);
        try {
            ServerBootstrap bootstrap = new ServerBootstrap();
            bootstrap.group(boss, workers).channel(NioServerSocketChannel.class)
                    .option(ChannelOption.SO_BACKLOG, 128).childOption(ChannelOption.TCP_NODELAY, true)
                    .childHandler(new ChannelInitializer<SocketChannel>() {
                        @Override protected void initChannel(SocketChannel ch) {
                            ch.pipeline().addLast(new HttpServerCodec());
                            ch.pipeline().addLast(new OversizeGuard(maxRequestBodyBytes,
                                    (ctx, status, message, closeAfterWrite) -> writeError(ctx, status, message, closeAfterWrite)));
                            ch.pipeline().addLast(new HttpObjectAggregator(maxRequestBodyBytes));
                            ch.pipeline().addLast(new MuseHandler());
                        }
                    });
            channel = bootstrap.bind(host, requestedPort).syncUninterruptibly().channel();
            return this;
        } catch (RuntimeException failure) {
            close();
            throw failure;
        }
    }
    public int port() {
        if (channel == null) throw new IllegalStateException("HTTP 服务尚未启动");
        return ((java.net.InetSocketAddress) channel.localAddress()).getPort();
    }

    /** 声明体长或实际累积体长超限的请求，在进入聚合器前直接得到带信封的 413（Netty 自带的 413 无响应体，客户端无法解析）。 */
    /**
     * 写错误响应。closeAfterWrite=false 时**不主动关连接**：客户端还在上传请求体时关连接，TCP 会因接收缓冲区
     * 仍有未读数据而发 RST，客户端在读响应头阶段就收到连接重置，**根本读不到 413 与信封体**
     * （java.net.http 抛 Http1Response$HeadersReader.onReadError）。
     */
    private interface ErrorWriter {
        void write(ChannelHandlerContext ctx, int status, String message, boolean closeAfterWrite);
    }

    /** 拒绝超限请求后，等待客户端读完 413 响应再关闭连接的宽限时间（毫秒）；来自 muse_setting。 */
    private final long rejectCloseGraceMillis;
    private static final class OversizeGuard extends ChannelInboundHandlerAdapter {
        private final int maxContentLength;
        private final ErrorWriter writer;
        /** 每个连接一条独立 pipeline，实例字段即按连接隔离；新请求起始消息时复位。 */
        private int received;
        private boolean rejected;

        OversizeGuard(int maxContentLength, ErrorWriter writer) {
            this.maxContentLength = maxContentLength;
            this.writer = writer;
        }

        @Override public void channelRead(ChannelHandlerContext ctx, Object msg) {
            if (rejected) {
                io.netty.util.ReferenceCountUtil.release(msg);
                return;
            }
            if (msg instanceof HttpRequest request) {
                received = 0;
                long declared;
                try { declared = HttpUtil.getContentLength(request, -1); }
                catch (NumberFormatException malformed) { declared = -1; } // 非法头交给编解码器/聚合器按原有路径处理
                if (declared > maxContentLength) {
                    reject(ctx, msg);
                    return;
                }
            } else if (msg instanceof HttpContent content) {
                received += content.content().readableBytes();
                if (received > maxContentLength) {
                    reject(ctx, msg);
                    return;
                }
            }
            ctx.fireChannelRead(msg);
        }

    private void reject(ChannelHandlerContext ctx, Object msg) {
        rejected = true;
        io.netty.util.ReferenceCountUtil.release(msg);
        writer.write(ctx, 413, "请求体过大，超出 " + maxContentLength + " 字节限制", false);
    }
    }

    private void writeError(ChannelHandlerContext ctx, int status, String message, boolean closeAfterWrite) {
        String traceId = UUID.randomUUID().toString();
        byte[] body;
        try { body = json.writeValueAsBytes(envelope(status, message, null, traceId)); }
        catch (com.fasterxml.jackson.core.JsonProcessingException impossible) { ctx.close(); return; }
        FullHttpResponse response = new DefaultFullHttpResponse(HttpVersion.HTTP_1_1,
                HttpResponseStatus.valueOf(status), Unpooled.wrappedBuffer(body));
        response.headers().set(HttpHeaderNames.CONTENT_TYPE, "application/json; charset=UTF-8");
        response.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, body.length);
        response.headers().set("X-Trace-Id", traceId);
        if (closeAfterWrite) {
            ctx.writeAndFlush(response).addListener(ChannelFutureListener.CLOSE);
        } else {
            // The client is still uploading the oversized body when we reject it. Closing right away makes the
            // TCP stack send RST (there is unread data in the receive buffer), and the client then fails while
            // reading the response headers instead of receiving the 413 envelope.
            // Closing immediately after the write has the same problem, so wait a short grace period: the
            // response is already flushed, so a well-behaved client reads it within that window, and the
            // connection is closed afterwards so no socket is leaked.
            response.headers().set(HttpHeaderNames.CONNECTION, "close");
            ctx.writeAndFlush(response).addListener(future ->
                    ctx.executor().schedule(() -> ctx.close(), rejectCloseGraceMillis, java.util.concurrent.TimeUnit.MILLISECONDS));
        }
    }

    private final class MuseHandler extends SimpleChannelInboundHandler<FullHttpRequest> {
        @Override protected void channelRead0(ChannelHandlerContext ctx, FullHttpRequest request) {
            FullHttpRequest retained = request.retain();
            apiExecutor.execute(() -> {
                // 网页版静态资源（M1，2026-12-12）：/ui 免 Bearer（浏览器首屏），白名单防穿越 —— 见调研文档 §3。
                // 分流放在 route() 之外：静态响应不是 JSON 信封，也不进契约路由集（第 94~97 步只认 /api/muse 与 /health）。
                String uiPath = new QueryStringDecoder(retained.uri()).path();
                if (uiPath.equals("/ui") || uiPath.startsWith("/ui/")) {
                    FullHttpResponse page = serveWebUi(uiPath);
                    retained.release();
                    ctx.executor().execute(() -> ctx.writeAndFlush(page).addListener(ChannelFutureListener.CLOSE));
                    return;
                }
                ApiResponse response;
                try { response = route(retained); }
                finally { retained.release(); }
                ctx.executor().execute(() -> {
                    FullHttpResponse nettyResponse = new DefaultFullHttpResponse(HttpVersion.HTTP_1_1,
                            HttpResponseStatus.valueOf(response.status()), Unpooled.wrappedBuffer(response.body()));
                    nettyResponse.headers().set(HttpHeaderNames.CONTENT_TYPE, "application/json; charset=UTF-8");
                    nettyResponse.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, response.body().length);
                    nettyResponse.headers().set("X-Trace-Id", response.traceId());
                    ctx.writeAndFlush(nettyResponse).addListener(ChannelFutureListener.CLOSE);
                });
            });
        }
@Override public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        LOG.warn("Muse HTTP 连接异常: {}", cause.toString());
        ctx.close();
    }
    }

    /** 网页版静态资源（M1，2026-12-12）：classpath /webui/ 白名单单文件，免 Bearer；穿越与非常名字符一律 404。 */
    private FullHttpResponse serveWebUi(String path) {
        String file = path.equals("/ui") ? "index.html" : path.substring("/ui/".length());
        byte[] body = null;
        if (file.matches("[A-Za-z0-9][A-Za-z0-9._-]*")) {
            try (java.io.InputStream in = getClass().getResourceAsStream("/webui/" + file)) {
                if (in != null) body = in.readAllBytes();
            } catch (Exception error) {
                LOG.warn("Muse WebUI 读取失败: {}", file, error);
            }
        }
        if (body == null) {
            return new DefaultFullHttpResponse(HttpVersion.HTTP_1_1, HttpResponseStatus.NOT_FOUND,
                    Unpooled.wrappedBuffer("页面不存在".getBytes(StandardCharsets.UTF_8)));
        }
        String contentType = file.endsWith(".html") ? "text/html; charset=UTF-8"
                : file.endsWith(".js") ? "text/javascript; charset=UTF-8"
                : file.endsWith(".css") ? "text/css; charset=UTF-8"
                : "application/octet-stream";
        FullHttpResponse response = new DefaultFullHttpResponse(HttpVersion.HTTP_1_1, HttpResponseStatus.OK, Unpooled.wrappedBuffer(body));
        response.headers().set(HttpHeaderNames.CONTENT_TYPE, contentType);
        response.headers().setInt(HttpHeaderNames.CONTENT_LENGTH, body.length);
        response.headers().set(HttpHeaderNames.CACHE_CONTROL, "no-cache");
        return response;
    }

    private ApiResponse route(FullHttpRequest request) {
        String traceId = UUID.randomUUID().toString();
        try {
            QueryStringDecoder query = new QueryStringDecoder(request.uri());
            String path = query.path();
            String method = request.method().name();
            if ("GET".equals(method) && "/health".equals(path)) {
                return success(Map.of("status", "UP", "service", "hermitix-muse"), traceId);
            }
            // 网页登录（M2）：显式置于 authenticate 之前（凭据交换端点本身免 Bearer），与 /ui 静态豁免同族。
            if ("POST".equals(method) && "/api/web/login".equals(path)) {
                return webLogin(body(request), traceId);
            }
            if (!path.startsWith("/api/muse/")) throw new HttpError(404, "接口不存在");
            authenticate(request);
            Set<String> allowed = allowedMethods(path);
            if (allowed != null && !allowed.contains(method)) {
                throw new HttpError(405, "方法不允许: " + method + " " + path);
            }
            if ("GET".equals(method) && "/api/muse/categories".equals(path)) return success(service.categories("local"), traceId);
            if ("GET".equals(method) && "/api/muse/bootstrap".equals(path)) return success(service.bootstrap("local"), traceId);
            if ("GET".equals(method) && "/api/muse/materials".equals(path)) {
                // 词条管理分页（V12）：category 可空=全部分类；q 关键词；status 过滤；sort 白名单；page/size 分页（size<=0 取设置默认）。
                String category = parameter(query, "category", null);
                String keyword = parameter(query, "q", "");
                String status = parameter(query, "status", null);
                String sort = parameter(query, "sort", "recent");
                int page = integer(parameter(query, "page", "1"));
                int size = integer(parameter(query, "size", "0"));
                return success(service.materialsPage(
                        new MuseMaterialQuery(category, keyword, status, sort, page, size), "local"), traceId);
            }
            if ("POST".equals(method) && "/api/muse/materials".equals(path)) {
                MuseMaterialInput payload = json.readValue(body(request), MuseMaterialInput.class);
                return success(service.createMaterial(payload, "local"), traceId);
            }
            // 批量导入导出（V14）：精确路径，必须置于 materials/{id} 前缀分支之前，避免被单段 ID 解析吞掉
            if ("POST".equals(method) && "/api/muse/materials/import".equals(path)) {
                MuseMaterialImportPayload payload = json.readValue(body(request), MuseMaterialImportPayload.class);
                return success(service.importMaterials(payload.items(), "local"), traceId);
            }
            if ("GET".equals(method) && "/api/muse/materials/export".equals(path)) {
                return success(service.exportMaterials(parameter(query, "category", null), "local"), traceId);
            }
            // 联网补全（refresh）：同为精确路径——曾被排在 materials/ 前缀分支之后，被单段 ID 解析吞掉报「词条操作仅支持 enable 或 disable」（S2 冒烟发现）
            if ("POST".equals(method) && "/api/muse/materials/refresh".equals(path)) {
                RefreshPayload payload = json.readValue(body(request), RefreshPayload.class);
                if (payload == null) throw new IllegalArgumentException("请求体不能为空：请提供 categories 字段");
                int limit = payload.limit() == null ? 20 : payload.limit();
                return success(service.refresh(payload.categories(), payload.query(), limit), traceId);
            }
            if ("POST".equals(method) && path.startsWith("/api/muse/materials/")) {
                String id = singlePathSegment(path, "/api/muse/materials/", "素材接口不存在");
                String action = parameter(query, "action", "");
                if ("enable".equals(action)) return success(service.setMaterialStatus(id, true, "local"), traceId);
                if ("disable".equals(action)) return success(service.setMaterialStatus(id, false, "local"), traceId);
                throw new IllegalArgumentException("词条操作仅支持 enable 或 disable");
            }
            if (("PUT".equals(method) || "DELETE".equals(method)) && path.startsWith("/api/muse/materials/")) {
                String id = singlePathSegment(path, "/api/muse/materials/", "素材接口不存在");
                if ("PUT".equals(method)) {
                    MuseMaterialInput payload = json.readValue(body(request), MuseMaterialInput.class);
                    return success(service.updateMaterial(id, payload, "local"), traceId);
                }
                service.deleteMaterial(id, "local");
                return success(Map.of("id", id, "deleted", true), traceId);
            }
            if ("GET".equals(method) && "/api/muse/projects".equals(path)) {
                return success(service.projects("local"), traceId);
            }
            if ("POST".equals(method) && "/api/muse/projects".equals(path)) {
                MuseProjectInput payload = json.readValue(body(request), MuseProjectInput.class);
                return success(service.createProject(payload, "local"), traceId);
            }
            if (path.startsWith("/api/muse/projects/")) {
                String id = singlePathSegment(path, "/api/muse/projects/", "项目不存在");
                if ("PUT".equals(method)) {
                    MuseProjectInput payload = json.readValue(body(request), MuseProjectInput.class);
                    return success(service.updateProject(id, payload, "local"), traceId);
                }
                if ("POST".equals(method)) {
                    String action = parameter(query, "action", "");
                    if ("archive".equals(action)) return success(service.archiveProject(id, "local"), traceId);
                    if ("restore".equals(action)) return success(service.restoreProject(id, "local"), traceId);
                    throw new HttpError(400, "项目操作仅支持 archive 或 restore");
                }
            }
            if ("GET".equals(method) && "/api/muse/purposes".equals(path)) {
                return success(service.purposes("local"), traceId);
            }
            if ("POST".equals(method) && "/api/muse/purposes".equals(path)) {
                MusePurposeInput payload = json.readValue(body(request), MusePurposeInput.class);
                return success(service.createPurpose(payload, "local"), traceId);
            }
            if (("PUT".equals(method) || "DELETE".equals(method)) && path.startsWith("/api/muse/purposes/")) {
                String id = singlePathSegment(path, "/api/muse/purposes/", "抽卡目的不存在");
                if ("PUT".equals(method)) {
                    MusePurposeInput payload = json.readValue(body(request), MusePurposeInput.class);
                    return success(service.updatePurpose(id, payload, "local"), traceId);
                }
                service.deletePurpose(id, "local");
                return success(Map.of("id", id, "deleted", true), traceId);
            }
            if ("GET".equals(method) && "/api/muse/preferences".equals(path)) {
                return success(service.preferences("local", parameter(query, "purposeId", null)), traceId);
            }
            if ("POST".equals(method) && "/api/muse/preferences".equals(path)) {
                MusePreferenceInput payload = json.readValue(body(request), MusePreferenceInput.class);
                return success(service.createPreference(payload, "local"), traceId);
            }
            if (("PUT".equals(method) || "DELETE".equals(method)) && path.startsWith("/api/muse/preferences/")) {
                String id = singlePathSegment(path, "/api/muse/preferences/", "偏好不存在");
                if ("PUT".equals(method)) {
                    MusePreferenceInput payload = json.readValue(body(request), MusePreferenceInput.class);
                    return success(service.updatePreference(id, payload, "local"), traceId);
                }
                service.deletePreference(id, "local");
                return success(Map.of("id", id, "deleted", true), traceId);
            }
            if ("GET".equals(method) && "/api/muse/tags".equals(path)) {
                return success(service.tags("local"), traceId);
            }
            if ("POST".equals(method) && "/api/muse/tags".equals(path)) {
                // 按 JSON 节点校验 name 类型：原先读 Map 再强转 String，body 为 null 或 name 非字符串时抛
                // NPE/ClassCastException → 落入 catch(Exception) → 500「服务端内部错误」（契约声明非法入参为 400）。
                // 注：Jackson 默认会把数字强转成字符串（123 → "123"），故不能用 record 强类型解析做类型判别。
                JsonNode tagNode = json.readTree(body(request));
                if (tagNode == null || !tagNode.isObject() || !tagNode.hasNonNull("name")
                        || !tagNode.get("name").isTextual()) {
                    throw new IllegalArgumentException("标签名称必须是字符串：请提供 name 字段");
                }
                return success(service.createTag(tagNode.get("name").asText(), "local"), traceId);
            }
            if ("POST".equals(method) && path.startsWith("/api/muse/tags/")) {
                String id = singlePathSegment(path, "/api/muse/tags/", "标签不存在");
                String action = parameter(query, "action", "");
                if ("rename".equals(action)) {
                    return success(service.renameTag(id, parameter(query, "name", null), "local"), traceId);
                }
                if ("merge".equals(action)) {
                    return success(service.mergeTag(id, parameter(query, "targetId", null), "local"), traceId);
                }
                if ("disable".equals(action)) { return success(service.disableTag(id, "local"), traceId); }
                if ("restore".equals(action)) { return success(service.restoreTag(id, "local"), traceId); }
                throw new IllegalArgumentException("不支持的标签操作: " + action);
            }
            if ("POST".equals(method) && "/api/muse/draws".equals(path)) {
                MuseDrawRequest payload = json.readValue(body(request), MuseDrawRequest.class);
                return success(service.draw(payload, "local"), traceId);
            }
            if ("GET".equals(method) && "/api/muse/draws".equals(path)) {
                boolean favoriteOnly = Boolean.parseBoolean(parameter(query, "favoriteOnly", "false"));
                return success(service.history("local", integer(parameter(query, "limit", "20")), favoriteOnly), traceId);
            }
            if ("GET".equals(method) && path.startsWith("/api/muse/draws/")) {
                String id = singlePathSegment(path, "/api/muse/draws/", "抽卡历史不存在");
                return success(service.historyItem(id, "local"), traceId);
            }
            if ("PATCH".equals(method) && path.startsWith("/api/muse/draws/")) {
                String id = singlePathSegment(path, "/api/muse/draws/", "抽卡历史不存在");
                HistoryPatch payload = json.readValue(body(request), HistoryPatch.class);
                return success(service.updateHistory(id, "local", payload.favorite(), payload.note()), traceId);
            }
            if ("DELETE".equals(method) && path.startsWith("/api/muse/draws/")) {
                String id = singlePathSegment(path, "/api/muse/draws/", "抽卡历史不存在");
                service.deleteHistory(id, "local");
                return success(Map.of("id", id, "deleted", true), traceId);
            }
            throw new HttpError(404, "接口不存在");
        } catch (HttpError error) {
            return failure(error.status, error.getMessage(), traceId);
        } catch (IllegalArgumentException | com.fasterxml.jackson.core.JacksonException error) {
            return failure(400, error.getMessage(), traceId);
        } catch (IllegalStateException error) {
            // 运行时业务配置缺失/非法等状态错误：返回可读信息，方便直接修正数据库配置
            LOG.error("Muse API 状态错误 traceId={}", traceId, error);
            return failure(500, error.getMessage() == null ? "服务端状态错误" : error.getMessage(), traceId);
        } catch (Exception error) {
            LOG.error("Muse API 内部错误 traceId={}", traceId, error);
            return failure(500, "服务端内部错误", traceId);
        }
    }

    /** 网页登录（M2）：用户名+密码换取 API Bearer Token；凭据来自环境，未配置返回 503，错误一律 401 不区分用户名/密码。 */
    private ApiResponse webLogin(String payload, String traceId) throws com.fasterxml.jackson.core.JacksonException {
        if (webUsername == null || webPassword == null) {
            return failure(503, "网页登录未配置：请在服务端环境设置 MUSE_WEB_USERNAME 与 MUSE_WEB_PASSWORD", traceId);
        }
        JsonNode node;
        try { node = json.readTree(payload == null || payload.isBlank() ? "{}" : payload); }
        catch (com.fasterxml.jackson.core.JacksonException error) { throw new IllegalArgumentException("请求体必须是 JSON"); }
        if (node == null || !node.isObject() || !node.hasNonNull("username") || !node.get("username").isTextual()
                || !node.hasNonNull("password") || !node.get("password").isTextual()) {
            throw new IllegalArgumentException("请提供 username 与 password 字段");
        }
        String username = node.get("username").asText();
        String password = node.get("password").asText();
        // 常量时间比较，且用户名/密码都参与（& 不短路），避免凭据差异泄漏时序信息；与 authenticate 同族。
        boolean userOk = MessageDigest.isEqual(username.getBytes(StandardCharsets.UTF_8), webUsername.getBytes(StandardCharsets.UTF_8));
        boolean passOk = MessageDigest.isEqual(password.getBytes(StandardCharsets.UTF_8), webPassword.getBytes(StandardCharsets.UTF_8));
        if (!(userOk & passOk)) {
            throw new HttpError(401, "用户名或密码不正确");
        }
        return success(Map.of("token", apiToken, "username", username), traceId);
    }

    private void authenticate(FullHttpRequest request) {
        String provided = request.headers().get(HttpHeaderNames.AUTHORIZATION);
        String expected = "Bearer " + apiToken;
        if (provided == null || !MessageDigest.isEqual(provided.getBytes(StandardCharsets.UTF_8), expected.getBytes(StandardCharsets.UTF_8))) {
            throw new HttpError(401, "缺少或无效的 Bearer Token");
        }
    }
    /** 返回已知路径允许的方法集合；未知路径返回 null（由调用方判 404）。 */
    private static Set<String> allowedMethods(String path) {
        Set<String> exact = EXACT_API_METHODS.get(path);
        if (exact != null) return exact;
        if (path.startsWith("/api/muse/materials/")) return Set.of("PUT", "DELETE", "POST");
        if (path.startsWith("/api/muse/draws/")) return Set.of("GET", "PATCH", "DELETE");
        if (path.startsWith("/api/muse/purposes/")) return Set.of("PUT", "DELETE");
        if (path.startsWith("/api/muse/preferences/")) return Set.of("PUT", "DELETE");
        if (path.startsWith("/api/muse/tags/")) return Set.of("POST");
        if (path.startsWith("/api/muse/projects/")) return Set.of("PUT", "POST");
        return null;
    }
    /** 取单段路径参数；空白或含多段一律按 404 处理，避免非法 ID 穿过路由层造成 400/404 语义漂移。 */
    private static String singlePathSegment(String path, String prefix, String notFoundMessage) {
        String id = path.substring(prefix.length());
        if (id.isBlank() || id.contains("/")) throw new HttpError(404, notFoundMessage);
        return id;
    }
    private String body(FullHttpRequest request) { return request.content().toString(StandardCharsets.UTF_8); }
    private static String parameter(QueryStringDecoder query, String name, String fallback) {
        List<String> values = query.parameters().get(name);
        return values == null || values.isEmpty() ? fallback : values.get(0);
    }
    private static int integer(String value) {
        try { return Integer.parseInt(value); } catch (NumberFormatException failure) { throw new IllegalArgumentException("数量参数必须是整数"); }
    }
    private ApiResponse success(Object data, String traceId) throws com.fasterxml.jackson.core.JsonProcessingException {
        return new ApiResponse(200, json.writeValueAsBytes(envelope(0, "ok", data, traceId)), traceId);
    }
    private ApiResponse failure(int status, String message, String traceId) {
        try { return new ApiResponse(status, json.writeValueAsBytes(envelope(status, message == null ? "请求失败" : message, null, traceId)), traceId); }
        catch (com.fasterxml.jackson.core.JsonProcessingException impossible) { throw new IllegalStateException(impossible); }
    }
    private static Map<String, Object> envelope(int code, String message, Object data, String traceId) {
        Map<String, Object> result = new java.util.LinkedHashMap<>();
        result.put("code", code);
        result.put("message", message);
        if (data != null) result.put("data", data);
        result.put("traceId", traceId);
        return result;
    }

    @Override public synchronized void close() {
        if (channel != null) { channel.close().syncUninterruptibly(); channel = null; }
        if (boss != null) { boss.shutdownGracefully(0, 0, TimeUnit.MILLISECONDS).syncUninterruptibly(); boss = null; }
        if (workers != null) { workers.shutdownGracefully(0, 0, TimeUnit.MILLISECONDS).syncUninterruptibly(); workers = null; }
        apiExecutor.shutdownNow();
    }
    private record ApiResponse(int status, byte[] body, String traceId) { }
    private record RefreshPayload(List<String> categories, String query, Integer limit) { }
    private record HistoryPatch(Boolean favorite, String note) { }
    private static final class HttpError extends RuntimeException {
        final int status;
        HttpError(int status, String message) { super(message); this.status = status; }
    }
}
