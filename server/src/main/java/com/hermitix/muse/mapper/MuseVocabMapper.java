package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseVocab;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MuseVocabMapper {
    /** 某分类启用中的全部词库行，按 sort_order、id 稳定排序。 */
    List<MuseVocab> listEnabledByCategory(@Param("category") String category);
}