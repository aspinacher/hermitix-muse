package com.hermitix.muse.model;

import java.util.List;

public record MuseDrawRequest(List<String> categories, int count, String format, boolean online, String query, Long seed) {
    public MuseDrawRequest(List<String> categories, int count, String format, boolean online, String query) {
        this(categories, count, format, online, query, null);
    }
}
