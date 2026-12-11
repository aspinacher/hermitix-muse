-- V17 拒绝超限请求后的连接关闭宽限（0.4.0）：服务端在拒绝超大请求体时不能立刻 close 连接。
-- 反硬编码纪律：此前宽限时间是一个 Java 常量（MuseHttpServer.REJECT_CLOSE_GRACE_MILLIS = 250），
-- 改库无法生效、不同环境无法调整；现改为 muse_setting 单一事实源。
-- 为什么需要这个宽限：客户端还在上传请求体时服务端 close，TCP 会因接收缓冲区仍有未读数据而发 RST，
-- 客户端在读响应头阶段就收到连接重置，根本拿不到 413 与信封体（契约承诺的 413 + traceId 落空）。
-- 宽限期内响应已 flush，守法客户端能读到 413；随后连接被关闭，不漏 socket。
-- 本文件在 H2 MODE=MySQL 与 MySQL 8.4 下均可执行。

INSERT INTO muse_setting (setting_key, setting_value, value_type, min_value, max_value, description) VALUES
('http.reject.close.grace.millis', '250', 'int', 0, 5000, '拒绝超限请求后延迟关闭连接的宽限毫秒数（0 = 立即关闭）');
