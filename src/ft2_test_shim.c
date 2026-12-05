// C for the Rust tests only (nothing here is linked into the program):
// message-box stand-ins that record the formatted text (so C and Rust loader
// messages can be compared), the C program's variadic message box functions
// that the reference C calls (the Rust program formats its text itself and
// calls the Rust functions), and setters.

#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <stdint.h>

static char msgLog[65536];
static size_t msgLogLen;
int16_t ft2_testSysReqAnswer = 1;

static void logAppend(const char *s)
{
	size_t n = strlen(s);
	if (msgLogLen + n + 2 >= sizeof (msgLog))
		return;

	memcpy(&msgLog[msgLogLen], s, n);
	msgLogLen += n;
	msgLog[msgLogLen++] = '\n';
	msgLog[msgLogLen] = '\0';
}

void ft2_testLoaderMsgBox(const char *fmt, ...)
{
	char buf[1024];
	va_list args;
	va_start(args, fmt);
	vsnprintf(buf, sizeof (buf), fmt, args);
	va_end(args);
	logAppend(buf);
}

// the Rust loaders' message box (takes the finished text)
void ft2_testLoaderMsgText(const char *text)
{
	logAppend(text);
}

int16_t ft2_testLoaderSysReq(int16_t type, const char *headline, const char *text, void (*checkBoxCallback)(void))
{
	char buf[1024];
	snprintf(buf, sizeof (buf), "[sysreq %d] %s: %s", type, headline, text);
	logAppend(buf);
	(void)checkBoxCallback;
	return ft2_testSysReqAnswer;
}

// returns the log so far (NUL-terminated) and clears it
const char *ft2_testTakeMsgLog(void)
{
	static char out[sizeof (msgLog)];
	memcpy(out, msgLog, msgLogLen + 1);
	msgLogLen = 0;
	msgLog[0] = '\0';
	return out;
}

// video/mouse/config setters for Rust tests
#include <stdbool.h>
#include "ft2_header.h"
#include "ft2_config.h"
#include "ft2_video.h"
#include "ft2_mouse.h"

void ft2_testSetFrameBuffer(uint32_t *frameBuffer) { video.frameBuffer = frameBuffer; }
void ft2_testSetPaletteColor(uint8_t paletteIndex, uint32_t color) { video.palette[paletteIndex] = color; }
void ft2_testSetMouse(int32_t x, int32_t y, bool left, bool right)
{
	mouse.x = x;
	mouse.y = y;
	mouse.leftButtonPressed = left;
	mouse.rightButtonPressed = right;
}
void ft2_testSetPtnChnNumbers(bool on) { config.ptnChnNumbers = on; }

void ft2_testSetMouseConfig(int16_t mouseType, int16_t mouseAnimType, uint8_t specialFlags2)
{
	config.mouseType = mouseType;
	config.mouseAnimType = mouseAnimType;
	config.specialFlags2 = specialFlags2;
}

// The C program's variadic message boxes, for the reference C (the Rust
// versions take finished text: showErrorMsg(), loaderMsgBoxText(), ...).

#include <stdarg.h>

void ft2_showErrorMsg(const char *text); // widgets/sysreqs.rs
int16_t okBox(int16_t type, const char *headline, const char *text, void (*checkBoxCallback)(void));
int16_t okBoxThreadSafe(int16_t type, const char *headline, const char *text, void (*checkBoxCallback)(void));

void showErrorMsgBox(const char *fmt, ...)
{
	char strBuf[512+1];
	va_list args;
	va_start(args, fmt);
	vsnprintf(strBuf, sizeof (strBuf)-1, fmt, args);
	va_end(args);
	ft2_showErrorMsg(strBuf);
}

// the reference C loaders' message box (the Rust loaders have their own, text-only)
void (*loaderMsgBox)(const char *, ...);

void myLoaderMsgBoxThreadSafe(const char *fmt, ...)
{
	char strBuf[512];
	va_list args;
	va_start(args, fmt);
	vsnprintf(strBuf, sizeof (strBuf), fmt, args);
	va_end(args);
	okBoxThreadSafe(0, "System message", strBuf, NULL);
}

void myLoaderMsgBox(const char *fmt, ...)
{
	char strBuf[512];
	va_list args;
	va_start(args, fmt);
	vsnprintf(strBuf, sizeof (strBuf), fmt, args);
	va_end(args);
	okBox(0, "System message", strBuf, NULL);
}

// points the reference C loaders' message box at the recording stand-in
void ft2_testInstallRefLoaderMsgBox(void)
{
	loaderMsgBox = ft2_testLoaderMsgBox;
}
