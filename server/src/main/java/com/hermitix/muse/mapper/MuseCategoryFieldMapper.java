package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseCategoryField;
import org.apache.ibatis.annotations.Param;

import java.util.List;

public interface MuseCategoryFieldMapper {
    List<MuseCategoryField> listAll();
    List<MuseCategoryField> listByCategory(@Param("categoryId") String categoryId);
}
