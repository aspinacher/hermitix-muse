package com.hermitix.muse.model;

import java.util.List;

/** 抽卡目的写入载荷；materialIds 为本次目的的词条组合（顺序即消费顺序）。 */
public record MusePurposeInput(String projectId, String name, String description, Boolean enabled, List<String> materialIds) { }
