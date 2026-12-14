cmake_minimum_required(VERSION 3.22.1)
project(nuzkyjni C)

add_library(nuzky SHARED IMPORTED)
set_target_properties(nuzky PROPERTIES IMPORTED_LOCATION ${CMAKE_SOURCE_DIR}/src/main/jniLibs/${ANDROID_ABI}/libnuzky.so)

add_library(nuzkyjni SHARED src/main/cpp/nuzky_jni.c)
target_include_directories(nuzkyjni PRIVATE ${CMAKE_SOURCE_DIR}/../ios)
target_link_options(nuzkyjni PRIVATE -Wl,-z,max-page-size=16384)
target_link_libraries(nuzkyjni nuzky)
