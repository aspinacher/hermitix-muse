package com.hermitix.muse.model;

/** 项目写入载荷：名称与说明；状态变更走独立的归档/恢复操作。 */
public record MuseProjectInput(String name, String description) { }
