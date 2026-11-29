package com.hermitix.muse.service;

import com.hermitix.muse.model.MuseCategory;
import com.hermitix.muse.model.MuseMaterial;
import java.util.List;

public interface MuseOnlineProvider {
    List<MuseMaterial> search(MuseCategory category, String query, int limit);
}
