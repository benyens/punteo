// Lo que ggml usa de Windows 11 y a MinGW 11 (el de Ubuntu 24.04) le falta.
#include <_mingw.h>
#if __MINGW64_VERSION_MAJOR < 12
typedef struct {
    unsigned long Version, ControlMask, StateMask;
} THREAD_POWER_THROTTLING_STATE;
#define THREAD_POWER_THROTTLING_CURRENT_VERSION 1
#define THREAD_POWER_THROTTLING_EXECUTION_SPEED 1
#endif
