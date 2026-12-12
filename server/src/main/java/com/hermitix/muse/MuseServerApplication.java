package com.hermitix.muse;

import com.hermitix.muse.service.MuseDataAccess;
import com.hermitix.muse.service.MuseRuntimeCatalog;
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
        MuseRuntimeCatalog catalog = new MuseRuntimeCatalog(data);
        // 请求体上限在 pipeline 创建前确定，只能启动时读取一次；修改后需重启进程。
        int maxRequestBodyBytes = catalog.settingInt("http.max.request.body");
        // The grace period before closing a rejected oversized request comes from muse_setting (V17): it is not a
        // Java constant, so an operator can tune it without a rebuild.
        long rejectCloseGraceMillis = catalog.settingInt("http.reject.close.grace.millis");
        MuseService service = new MuseService(data);
        MuseHttpServer server = new MuseHttpServer(config.host(), config.port(), service, config.apiToken(),
                config.webUsername(), config.webPassword(), maxRequestBodyBytes, rejectCloseGraceMillis).start();
        Runtime.getRuntime().addShutdownHook(new Thread(() -> {
            server.close();
            service.close();
            data.close();
        }, "muse-shutdown"));
        LOG.info("Hermitix Muse 独立服务已启动：http://{}:{}/health（请求体上限 {} 字节，来自 muse_setting）",
                config.host(), server.port(), maxRequestBodyBytes);
        new CountDownLatch(1).await();
    }
}
