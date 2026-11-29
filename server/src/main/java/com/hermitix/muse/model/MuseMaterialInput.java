package com.hermitix.muse.model;

import java.util.List;

public record MuseMaterialInput(String category, String name, String summary, List<String> tags) { }
