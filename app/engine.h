// The Rust side of Splat Viewer (src/lib.rs). Every call returns at once; the drawing happens on the engine's own thread.
#include <stdbool.h>
#include <stdint.h>

typedef struct Engine Engine;
typedef enum : int32_t { PhaseEmpty = 0, PhaseOpening = 1, PhaseReady = 2, PhaseFailed = 3 } Phase;
typedef struct {
    int32_t phase;
    /// the first full-quality picture is on screen
    bool drawn;
    /// standing at the opening view
    bool home;
    uint64_t splats;
    float light, lens;
} EngineState;

/// `changed` is called from other threads whenever the state is different.
Engine *_Nonnull engine_new(void *_Nonnull metal_layer, uint32_t width, uint32_t height, void (*_Nonnull changed)(void));
EngineState engine_state(const Engine *_Nonnull e);
/// Why the last file did not open. Returns the number of bytes written.
size_t engine_trouble(const Engine *_Nonnull e, char *_Nonnull out, size_t room);

void engine_open(const Engine *_Nonnull e, const char *_Nonnull path);
void engine_close(const Engine *_Nonnull e);
void engine_size(const Engine *_Nonnull e, uint32_t width, uint32_t height);
void engine_wake(const Engine *_Nonnull e);

/// All in pixels, except `zoom` (natural logarithm of the change in distance).
void engine_orbit(const Engine *_Nonnull e, float dx, float dy);
void engine_slide(const Engine *_Nonnull e, float dx, float dy);
void engine_zoom(const Engine *_Nonnull e, float by);
void engine_focus(const Engine *_Nonnull e, float x, float y);
/// Keeps walking until told 0 0 0.
void engine_walk(const Engine *_Nonnull e, float right, float up, float forward);

void engine_light(const Engine *_Nonnull e, float light);
void engine_lens(const Engine *_Nonnull e, float mm);
/// Colours everything with a LUT (a .cube file), or no longer if there is none. Reads the file before it returns: 0 if all is
/// well, else the number of bytes written about what went wrong; the look stays as it was then.
size_t engine_look(const Engine *_Nonnull e, const char *_Nullable path, char *_Nonnull out, size_t room);
/// How much of the LUT, 0 to 1.
void engine_look_strength(const Engine *_Nonnull e, float strength);
void engine_next_up(const Engine *_Nonnull e);
void engine_go_home(const Engine *_Nonnull e);
void engine_keep_view(const Engine *_Nonnull e);
void engine_full_sharpness(const Engine *_Nonnull e, bool always);

typedef void (*PictureDone)(void *_Nullable context, const uint8_t *_Nonnull rgb, uint32_t width, uint32_t height);
/// The present view at least `width` pixels wide.
void engine_picture(const Engine *_Nonnull e, uint32_t width, void *_Nullable context, PictureDone _Nonnull done);

/// Moves a kept opening view along with a renamed file.
void engine_renamed(const char *_Nonnull from, const char *_Nonnull to);

/// For the library, without a window: `picture` gets the opening view (at `width` x `height`), then `turns` smaller ones
/// (at half that size) going once round. Returns the number of splats, or 0 if the file can't be read.
uint64_t engine_cover(const char *_Nonnull path, uint32_t width, uint32_t height, uint32_t turns, void *_Nullable context, PictureDone _Nonnull picture);
