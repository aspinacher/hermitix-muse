package com.hermitix.muse.model;

import java.util.List;

/** 抽卡请求：purposeId 走「目的词条组合」通道，与 categories 直传通道互斥。 */
public record MuseDrawRequest(List<String> categories, int count, String format, boolean online, String query,
                              Long seed, String purposeId) { }
