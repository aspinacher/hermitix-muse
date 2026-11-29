package com.hermitix.muse;

import com.hermitix.muse.service.MuseDataAccess;
import com.hermitix.muse.service.MuseService;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.concurrent.CountDownLatch;

public final class MuseServerApplication {
    private static final Logger LOG = LoggerFactory.getLogger(MuseServerApplication.class);
    private MuseServerApplication() { }
    public static void main(String[] args) throws Exception {
        // 必须在创建 HttpClient 前设置，Java 才能读取 Windows/macOS 系统代理。
        System.setProperty("java.net.useSystemProxies", System.getenv().getOrDefault("MUSE_USE_SYSTEM_PROXY", "true"));
        MuseConfig config = MuseConfig.load();
        MuseDataAccess data = new MuseDataAccess(config);
        data.migrate();
        MuseService service = new MuseService(data);
        MuseHttpServer server = new MuseHttpServer(config.host(), config.port(), service, config.apiToken()).start();
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            server.close();
            service.close();
            data.close();
        }, "muse-shutdown"));
        LOG.info("Hermitix Muse 独立服务已启动：http://{}:{}/health", config.host(), server.port());
        new CountDownLatch(1).await();
    }
}
