-keep class expo.modules.nuzkyengine.Engine { *; }

# expo-gl 58 has no rules of its own: Expo makes its view by reflection, and its C++ calls back into GLContext by name.
-keep class expo.modules.gl.** { *; }
