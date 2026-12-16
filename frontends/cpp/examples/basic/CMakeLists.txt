cmake_minimum_required(VERSION 3.14)
project(hegel_example LANGUAGES CXX)

find_package(hegel REQUIRED)
add_executable(example main.cpp)
target_compile_features(example PRIVATE cxx_std_20)
target_link_libraries(example PRIVATE hegel::hegel)
