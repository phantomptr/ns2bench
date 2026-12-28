#pragma once
#define NAME "ns2bench"
#define CARD "sdmc:"
#define DIR "/kaihen/plugins/" NAME
#define MANUAL DIR "/flags/manual.flag" /* kaiHEN does not start it by itself while this is there */
#define CONFIG "/config/ns2bench"
#define TOKEN CONFIG "/token"
#define GUARD CONFIG "/running" /* there for its first minute, see start.h */
