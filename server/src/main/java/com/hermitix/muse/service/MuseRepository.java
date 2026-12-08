package com.hermitix.muse.service;

import java.util.function.Supplier;

public interface MuseRepository extends AutoCloseable {
    <T> T mapper(Class<T> mapperType);

    /**
     * 在单一数据库事务内执行一段工作：全部 mapper 调用共享同一会话，正常结束提交、
     * 抛异常回滚（原子提交单元）。用于「一次业务写 = 多条语句」的场景（目的与其词条组合整体替换等）。
     * 实现要求：事务内的 mapper 调用必须走同一 SqlSession，否则各语句各自自动提交、失去原子性。
     */
    <T> T inTransaction(Supplier<T> work);

    @Override void close();
}
