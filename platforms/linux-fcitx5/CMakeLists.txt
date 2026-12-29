cmake_minimum_required(VERSION 3.16)
# The workspace manifest is the single source of the version number.
file(STRINGS "${CMAKE_CURRENT_SOURCE_DIR}/../../Cargo.toml" VKEY_VERSION_LINE
     REGEX "^version = \"" LIMIT_COUNT 1)
# CMake versions have no pre-release part (`1.2.0-rc.1`).
string(REGEX MATCH "[0-9]+\\.[0-9]+\\.[0-9]+" VKEY_VERSION "${VKEY_VERSION_LINE}")
project(vkey-fcitx5 VERSION "${VKEY_VERSION}" LANGUAGES CXX)

if(NOT CMAKE_BUILD_TYPE AND NOT CMAKE_CONFIGURATION_TYPES)
    set(CMAKE_BUILD_TYPE Release CACHE STRING "Build type" FORCE)
endif()

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

include(GNUInstallDirs)
find_package(Fcitx5Core REQUIRED)
# Optional (fcitx5-modules-dev): read the clipboard through Fcitx5 instead of running a program.
find_package(Fcitx5Module QUIET COMPONENTS Clipboard)
if(DEFINED FCITX_INSTALL_CMAKECONFIG_DIR)
    include("${FCITX_INSTALL_CMAKECONFIG_DIR}/Fcitx5Core/Fcitx5CoreMacros.cmake" OPTIONAL)
endif()

if(NOT FCITX_INSTALL_ADDONDIR)
    set(FCITX_INSTALL_ADDONDIR "${CMAKE_INSTALL_FULL_LIBDIR}/fcitx5")
endif()
if(NOT FCITX_INSTALL_PKGDATADIR)
    set(FCITX_INSTALL_PKGDATADIR "${CMAKE_INSTALL_FULL_DATADIR}/fcitx5")
endif()

set(VKEY_RUST_LIB "" CACHE FILEPATH "Path to libvkey_fcitx5.a built by Cargo")
if(NOT VKEY_RUST_LIB)
    set(VKEY_RUST_LIB "${CMAKE_CURRENT_SOURCE_DIR}/../../target/release/libvkey_fcitx5.a")
endif()

add_library(vkey MODULE cpp/vkey_fcitx5.cpp)
target_compile_options(vkey PRIVATE -Wall -Wextra)
target_include_directories(vkey PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/include")
target_link_libraries(vkey PRIVATE Fcitx5::Core "${VKEY_RUST_LIB}" dl pthread m)
if(TARGET Fcitx5::Module::Clipboard)
    target_link_libraries(vkey PRIVATE Fcitx5::Module::Clipboard)
    target_compile_definitions(vkey PRIVATE VKEY_HAS_CLIPBOARD_ADDON)
else()
    message(STATUS "Fcitx5's clipboard module was not found: macros read the clipboard with a program")
endif()
# Export only the addon's entry point, and leave out the parts of Rust's library that nothing uses.
target_link_options(vkey PRIVATE "LINKER:--exclude-libs,ALL" "LINKER:--gc-sections")
set_target_properties(vkey PROPERTIES PREFIX "")

configure_file(
    "${CMAKE_CURRENT_SOURCE_DIR}/data/vkey-addon.conf.in"
    "${CMAKE_CURRENT_BINARY_DIR}/vkey-addon.conf"
    @ONLY
)

install(TARGETS vkey DESTINATION "${FCITX_INSTALL_ADDONDIR}")
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/vkey-addon.conf"
        DESTINATION "${FCITX_INSTALL_PKGDATADIR}/addon"
        RENAME "vkey.conf")
install(FILES "${CMAKE_CURRENT_SOURCE_DIR}/data/vkey.conf"
        DESTINATION "${FCITX_INSTALL_PKGDATADIR}/inputmethod")
