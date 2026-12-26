// Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

// Robust Contrast Adaptive Sharpening from FidelityFX FSR 1 by AMD
// (ffx_fsr1.h, FsrRcasF with FSR_RCAS_DENOISE), written for mpv by BeaverTV.
// It works on the finished picture, after mpv made it as large as the screen.
// The divisions are exact ones, and never by zero.
//
// It has no WHEN: after ArtCNN, NATIVE_CROPPED is the picture that ArtCNN made
// and not the video, so the size does not tell here. The app looks at it.

//!DESC RCAS (sharpen)
//!HOOK OUTPUT
//!BIND HOOKED

// How many times the strength is halved: 0.0 is the strongest.
#define STOPS 0.5
// Any more than this looks unnatural.
#define LIMIT (0.25 - 1.0 / 16.0)

float most(vec3 v) {
	return max(v.r, max(v.g, v.b));
}

vec3 at(float x, float y) {
	return clamp(HOOKED_texOff(vec2(x, y)).rgb, 0.0, 1.0);
}

vec4 hook() {
	//    b
	//  d e f
	//    h
	vec4 middle = HOOKED_texOff(vec2(0.0, 0.0));
	vec3 e = clamp(middle.rgb, 0.0, 1.0);
	vec3 b = at(0.0, -1.0);
	vec3 d = at(-1.0, 0.0);
	vec3 f = at(1.0, 0.0);
	vec3 h = at(0.0, 1.0);

	// As strong as it goes without leaving the range from black to white.
	vec3 low = min(min(b, d), min(f, h));
	vec3 high = max(max(b, d), max(f, h));
	vec3 to_black = min(low, e) / max(4.0 * high, vec3(1e-5));
	vec3 to_white = (1.0 - max(high, e)) / min(4.0 * low - 4.0, vec3(-1e-5));
	float lobe = clamp(most(max(-to_black, to_white)), -LIMIT, 0.0) * exp2(-STOPS);

	// A dot that differs from all four around it is more likely noise than an
	// edge, and gets half.
	const vec3 luma = vec3(0.5, 1.0, 0.5);
	float bl = dot(b, luma), dl = dot(d, luma), el = dot(e, luma);
	float fl = dot(f, luma), hl = dot(h, luma);
	float range = max(max(max(bl, dl), max(fl, hl)), el) - min(min(min(bl, dl), min(fl, hl)), el);
	float noise = abs(0.25 * (bl + dl + fl + hl) - el) / max(range, 1e-5);
	lobe *= 1.0 - 0.5 * clamp(noise, 0.0, 1.0);

	return vec4((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), middle.a);
}
