package com.hermitix.muse;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.SerializationFeature;
import com.fasterxml.jackson.datatype.jsr310.JavaTimeModule;
import com.hermitix.muse.model.MuseDrawRequest;
import com.hermitix.muse.model.MuseMaterialInput;
import com.hermitix.muse.service.MuseService;
import io.netty.bootstrap.ServerBootstrap;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.ChannelOption;
import io.netty.channel.SimpleChannelInboundHandler;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.SocketChannel;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import io.netty.handler.codec.http.DefaultFullHttpResponse;
import io.netty.handler.codec.http.FullHttpRequest;
import io.netty.handler.codec.http.FullHttpResponse;
import io.netty.handler.codec.http.HttpHeaderNames;
import io.netty.handler.codec.http.HttpObjectAggregator;
import io.netty.handler.codec.http.HttpResponseStatus;
import io.netty.handler.codec.http.HttpServerCodec;
import io.netty.handler.codec.http.HttpVersion;
import io.netty.handler.codec.http.QueryStringDecoder;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;

public final class MuseHttpServer implements AutoCloseable {
    private static final Logger LOG = LoggerFactory.getLogger(MuseHttpServer.class);
    private final String host;
    private final int requestedPort;
    private final MuseService service;
    private final String apiToken;
    private final ObjectMapper json;
    private final ExecutorService apiExecutor = Executors.newVirtualThreadPerTaskExecutor();
    private NioEventLoopGroup boss;
    private NioEventLoopGroup workers;
    private Channel channel;

    public MuseHttpServer(String host, int port, MuseService service, String apiToken) {
        this.host = host;
        this.requestedPort = port;
        this.service = service;
        this.apiToken = apiToken;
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
                            ch.pipeline().addLast(new HttpObjectAggregator(2_000_000));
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

    private final class MuseHandler extends SimpleChannelInboundHandler<FullHttpRequest> {
        @Override protected void channelRead0(ChannelHandlerContext ctx, FullHttpRequest request) {
            FullHttpRequest retained = request.retain();
            apiExecutor.execute(() -> {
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

    private ApiResponse route(FullHttpRequest request) {
        String traceId = UUID.randomUUID().toString();
        try {
            QueryStringDecoder query = new QueryStringDecoder(request.uri());
            String path = query.path();
            String method = request.method().name();
            if ("GET".equals(method) && "/health".equals(path)) {
                return success(Map.of("status", "UP", "service", "hermitix-muse"), traceId);
            }
            if (!path.startsWith("/api/muse/")) throw new HttpError(404, "接口不存在");
            authenticate(request);
            if ("GET".equals(method) && "/api/muse/categories".equals(path)) return success(service.categories("local"), traceId);
            if ("GET".equals(method) && "/api/muse/materials".equals(path)) {
                String category = parameter(query, "category", "character");
                String keyword = parameter(query, "q", "");
                int limit = integer(parameter(query, "limit", "50"));
                return success(service.materials(category, keyword, limit, "local"), traceId);
            }
            if ("POST".equals(method) && "/api/muse/materials".equals(path)) {
                MuseMaterialInput payload = json.readValue(body(request), MuseMaterialInput.class);
                return success(service.createMaterial(payload, "local"), traceId);
            }
            if (("PUT".equals(method) || "DELETE".equals(method)) && path.startsWith("/api/muse/materials/")) {
                String id = path.substring("/api/muse/materials/".length());
                if (id.isBlank() || id.contains("/") || "refresh".equals(id)) throw new HttpError(404, "素材接口不存在");
                if ("PUT".equals(method)) {
                    MuseMaterialInput payload = json.readValue(body(request), MuseMaterialInput.class);
                    return success(service.updateMaterial(id, payload, "local"), traceId);
                }
                service.deleteMaterial(id, "local");
                return success(Map.of("id", id, "deleted", true), traceId);
            }
            if ("POST".equals(method) && "/api/muse/materials/refresh".equals(path)) {
                RefreshPayload payload = json.readValue(body(request), RefreshPayload.class);
                int limit = payload.limit() == null ? 20 : payload.limit();
                return success(service.refresh(payload.categories(), payload.query(), limit), traceId);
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
                String id = path.substring("/api/muse/draws/".length());
                if (id.isBlank() || id.contains("/")) throw new HttpError(404, "抽卡历史不存在");
                return success(service.historyItem(id, "local"), traceId);
            }
            if ("PATCH".equals(method) && path.startsWith("/api/muse/draws/")) {
                String id = path.substring("/api/muse/draws/".length());
                HistoryPatch payload = json.readValue(body(request), HistoryPatch.class);
                return success(service.updateHistory(id, "local", payload.favorite(), payload.note()), traceId);
            }
            if ("DELETE".equals(method) && path.startsWith("/api/muse/draws/")) {
                String id = path.substring("/api/muse/draws/".length());
                service.deleteHistory(id, "local");
                return success(Map.of("id", id, "deleted", true), traceId);
            }
            throw new HttpError(404, "接口不存在");
        } catch (HttpError error) {
            return failure(error.status, error.getMessage(), traceId);
        } catch (IllegalArgumentException | com.fasterxml.jackson.core.JacksonException error) {
            return failure(400, error.getMessage(), traceId);
        } catch (Exception error) {
            LOG.error("Muse API 内部错误 traceId={}", traceId, error);
            return failure(500, "服务端内部错误", traceId);
        }
    }

    private void authenticate(FullHttpRequest request) {
        String provided = request.headers().get(HttpHeaderNames.AUTHORIZATION);
        String expected = "Bearer " + apiToken;
        if (provided == null || !MessageDigest.isEqual(provided.getBytes(StandardCharsets.UTF_8), expected.getBytes(StandardCharsets.UTF_8))) {
            throw new HttpError(401, "缺少或无效的 Bearer Token");
        }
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
