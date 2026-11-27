// Apple Intelligence / Siri inspired prismatic screen-edge shader for Wayland (Hyprland).
// Note: #version header (300 es or 330 core) is prepended dynamically at GL context init.

in vec2 v_uv;
out vec4 fragColor;

uniform vec2 u_resolution;
uniform float u_time;
uniform float u_intensity;     // 0.0 (hidden) -> 1.0 (active)
uniform float u_audio_level;   // 0.0 -> 1.0 smoothed RMS from mic or TTS
uniform float u_corner_radius; // Synced from Hyprland decoration:rounding
uniform int u_mode;            // 0=Listening, 1=Thinking, 2=ToolRunning, 3=Speaking

vec3 siriPalette(float phase, int mode) {
    // Authentic 5-stop Apple Intelligence spectrum: Cyan -> Blue -> Violet -> Magenta -> Amber
    vec3 c0 = vec3(0.04, 0.88, 1.00); // Cyan
    vec3 c1 = vec3(0.24, 0.50, 0.99); // Siri Blue
    vec3 c2 = vec3(0.67, 0.30, 0.98); // Electric Violet
    vec3 c3 = vec3(0.97, 0.24, 0.58); // Rose Magenta
    vec3 c4 = vec3(1.00, 0.58, 0.20); // Warm Coral / Amber

    if (mode == 2) {
        // Tool execution: heighten warm amber & electric cyan contrast
        c1 = vec3(0.08, 0.95, 0.85);
        c3 = vec3(1.00, 0.72, 0.16);
    }

    float t = fract(phase) * 5.0;
    int idx = int(floor(t));
    float f = smoothstep(0.0, 1.0, fract(t));

    if (idx == 0) return mix(c0, c1, f);
    if (idx == 1) return mix(c1, c2, f);
    if (idx == 2) return mix(c2, c3, f);
    if (idx == 3) return mix(c3, c4, f);
    return mix(c4, c0, f);
}

void main() {
    if (u_intensity <= 0.002) {
        discard;
    }

    vec2 fragCoord = v_uv * u_resolution;
    vec2 halfRes = u_resolution * 0.5;
    float r = max(u_corner_radius, 14.0);

    // Signed distance from screen inner rounded border (0 at screen edge, positive inward)
    vec2 p = fragCoord - halfRes;
    vec2 q = abs(p) - (halfRes - vec2(r));
    float sdfOuter = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
    float edgeDist = max(-sdfOuter, 0.0);

    // Early discard for >85% of center screen pixels: near-zero GPU load on Intel Iris Xe
    float maxReach = (42.0 + u_audio_level * 38.0) * u_intensity;
    if (edgeDist > maxReach) {
        discard;
    }

    float angle = atan(p.y, p.x); // -PI .. PI

    float speed = 0.22;
    if (u_mode == 1) speed = 0.52;      // Faster shimmer while thinking
    else if (u_mode == 2) speed = 0.68; // Energetic pulse during agent tool calls
    else if (u_mode == 3) speed = 0.30; // Smooth flow while speaking

    // Multi-lobe liquid wave modulation along the perimeter
    float wave1 = sin(angle * 3.0 + u_time * 2.1);
    float wave2 = sin(angle * 5.0 - u_time * 2.9);
    float wave3 = sin(angle * 2.0 + u_time * 1.3);
    float organicWave = (wave1 * 0.45 + wave2 * 0.30 + wave3 * 0.25);

    // Phase shifts smoothly around the screen perimeter with subtle organic warp
    float phase = (angle / 6.2831853) + 0.5 + u_time * speed + organicWave * 0.08;
    vec3 baseCol = siriPalette(phase, u_mode);

    // Secondary counter-rotating lobe for richer colour blending
    float phase2 = -(angle / 6.2831853) + u_time * (speed * 0.65) - wave2 * 0.06;
    vec3 col2 = siriPalette(phase2 + 0.33, u_mode);
    vec3 color = mix(baseCol, col2, 0.35);

    // Dynamic glow thickness modulated by real-time voice RMS and liquid wave
    float audioBoost = 1.0 + u_audio_level * 1.35;
    float dynamicWidth = (11.5 + organicWave * 3.8 * (0.45 + u_audio_level)) * audioBoost * u_intensity;
    dynamicWidth = max(dynamicWidth, 2.5);

    // Dual-layer falloff: crisp luminous bezel core + soft atmospheric bloom
    float core = exp(-edgeDist * 0.36);
    float halo = exp(-edgeDist / dynamicWidth);
    float outerFade = 1.0 - smoothstep(maxReach * 0.65, maxReach, edgeDist);

    float alpha = clamp((core * 0.78 + halo * 0.56) * outerFade * u_intensity, 0.0, 0.96);

    // Subtle hot-white highlight right along the very edge (0..3px)
    vec3 finalCol = mix(color, vec3(1.0), core * 0.38);

    // Wayland expects premultiplied alpha
    fragColor = vec4(finalCol * alpha, alpha);
}
