package com.hermitix.muse.service;

import com.hermitix.muse.MuseH2DataAccess;
import com.hermitix.muse.mapper.MuseMappers;
import com.hermitix.muse.mapper.MuseMaterialMapper;
import com.hermitix.muse.model.MuseMaterial;
import org.junit.jupiter.api.Test;

import java.lang.reflect.Proxy;
import java.time.LocalDateTime;
import java.util.List;
import java.util.Random;
import java.util.UUID;

import static org.junit.jupiter.api.Assertions.*;

class MuseStorageFailureTest {
    @Test void storageFailureIsNotMisreportedAsDuplicateOrNetworkFailure() {
        MuseH2DataAccess data = MuseH2DataAccess.start();
        data.migrate();
        data.registerMappers(MuseMappers.all());
        MuseRepository failing = new MuseRepository() {
            @Override @SuppressWarnings("unchecked") public <T> T mapper(Class<T> type) {
                T delegate = data.mapper(type);
                if (!MuseMaterialMapper.class.equals(type)) return delegate;
                return (T) Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[]{type}, (proxy, method, args) -> {
                    if ("insert".equals(method.getName())) throw new IllegalStateException("simulated storage outage");
                    return method.invoke(delegate, args);
                });
            }
            @Override public <T> T inTransaction(java.util.function.Supplier<T> work) { return data.inTransaction(work); }
            @Override public void close() { }
        };
        MuseService service = new MuseService(failing, (category, query, limit) -> List.of(material(category.id())), new Random(1));
        try {
            IllegalStateException failure = assertThrows(IllegalStateException.class, () -> service.refresh(List.of("character"), null, 1));
            assertTrue(failure.getMessage().contains("缓存写入失败"));
        } finally {
            service.close(); data.close();
        }
    }
    private static MuseMaterial material(String category) {
        MuseMaterial item = new MuseMaterial();
        item.setId(UUID.randomUUID().toString()); item.setCategory(category); item.setName("存储故障测试角色");
        item.setSummary("用于验证数据库故障不会被吞掉的完整描述。"); item.setSource("wikipedia"); item.setCreatedAt(LocalDateTime.now());
        return item;
    }
}
