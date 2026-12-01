package com.hermitix.muse.mapper;

import java.util.List;

public final class MuseMappers {
    private static final List<Class<?>> ALL = List.of(MuseMaterialMapper.class, MuseDrawMapper.class,
            MuseCategoryMapper.class, MuseSettingMapper.class, MuseVocabMapper.class, MusePurposeMapper.class,
            MuseProjectMapper.class, MusePreferenceMapper.class, MuseTagMapper.class, MuseMaterialTagMapper.class,
            MuseCategoryFieldMapper.class, MuseComboMapper.class);
    private MuseMappers() { }
    public static List<Class<?>> all() { return ALL; }
}
