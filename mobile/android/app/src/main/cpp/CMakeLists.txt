cmake_minimum_required(VERSION 3.22.1)
project(glyph_discord_bridge LANGUAGES CXX)

add_library(glyph_discord_bridge SHARED discord_bridge.cpp)
target_compile_features(glyph_discord_bridge PRIVATE cxx_std_20)
target_link_libraries(glyph_discord_bridge PRIVATE log)

if(GLYPH_HAS_DISCORD_SOCIAL_SDK)
    find_package(discord_partner_sdk REQUIRED CONFIG)
    target_compile_definitions(glyph_discord_bridge PRIVATE GLYPH_HAS_DISCORD_SOCIAL_SDK=1)
    target_link_libraries(glyph_discord_bridge PRIVATE discord_partner_sdk::discord_partner_sdk)
endif()
