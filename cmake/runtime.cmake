# Used for every CMake dependency, see .cargo/config.toml.
if(CMAKE_HOST_WIN32)
  set(CMAKE_POLICY_DEFAULT_CMP0091 NEW)
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded")
endif()
