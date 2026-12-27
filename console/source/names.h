#pragma once
#define NAME "ns2bench"
#define CARD "sdmc:"
#define DIR "/kaihen/plugins/" NAME
#define MANUAL DIR "/flags/manual.flag" /* kaiHEN does not start it by itself while this is there */
#define CONFIG "/config/ns2bench"
#define TOKEN CONFIG "/token"
#define GUARD CONFIG "/running" /* there while it runs: still there at a start means that the last one ended badly */
