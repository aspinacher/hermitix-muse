package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseCategory;
import org.apache.ibatis.annotations.Param;
import java.util.List;

public interface MuseCategoryMapper {
    List<MuseCategory> listEnabled();
    MuseCategory findById(@Param("id") String id);
}
