package com.hermitix.muse.service;

public interface MuseRepository extends AutoCloseable {
    <T> T mapper(Class<T> mapperType);
    @Override void close();
}
