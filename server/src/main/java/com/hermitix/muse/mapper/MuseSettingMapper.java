package com.hermitix.muse.mapper;

import com.hermitix.muse.model.MuseSetting;
import org.apache.ibatis.annotations.Param;
import java.util.List;

public interface MuseSettingMapper {
    MuseSetting findByKey(@Param("settingKey") String settingKey);
    List<MuseSetting> listAll();
}
