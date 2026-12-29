"""Cuts the frames from target/making into upright videos for phones.

    cargo test --release making_ -- --ignored
    python tools/montage.py            (needs Pillow, numpy and ffmpeg)

Writes videos/*.mp4, 1080 x 1920, 30 frames per second. Every picture and
every sound is made here, so there is nothing to clear with anyone.
A number after the command makes only that video; --still 3.2 writes one frame.
"""
import json, os, subprocess, sys, wave
from concurrent.futures import ThreadPoolExecutor
from functools import lru_cache
import numpy as np
from PIL import Image, ImageDraw, ImageEnhance, ImageFilter, ImageFont

W, H, FPS = 1080, 1920, 30
HOOK, HOLD, END = 54, 60, 75  # frames
INK, DIM, RED = (245, 242, 236), (168, 164, 156), (232, 62, 48)
FONTS = os.environ.get('FONTS', 'C:/Windows/Fonts/')
# Phones cover the top, the bottom and the right edge with their own buttons.
TOP, STAGE, BOTTOM = 190, 370, 1650

VIDEOS = [
    ('experiments_1', ['41', '50', '55', '44', '42', '51', '53', '45']),
    ('experiments_2', ['43', '46', '47', '56', '49', '54', '48', '52']),
]
TEXT = {
    '41': ('Unrolled', 'The head turns, a slit scans it line by line'),
    '42': ('Vertigo', 'Zoom in and roll the camera'),
    '43': ('The walls retreat', 'Walk backwards while zooming in'),
    '44': ('Seventeen moments', '17 flashes while the shutter stays open'),
    '45': ('Harmonograph', 'Seven lights on seven orbits'),
    '46': ('Carousel', 'Walk around it with the shutter open'),
    '47': ('Falling up', 'Turn gravity over'),
    '48': ('Colour field', 'Tilt the camera past stained glass'),
    '49': ('Two faces', 'Two flashes from two sides'),
    '50': ('Red, then green, then blue', 'Three lamps race past, one by one'),
    '51': ('Bubble chamber', 'Let the sparks draw'),
    '52': ('Ink', 'Pour ink over someone'),
    '53': ('Study of a head', 'Shake your head at a broken lens'),
    '54': ('Galaxy', 'Get pulled into a whirlpool'),
    '55': ('Late and early', 'A slit follows the street for six seconds'),
    '56': ('Broken lens', 'Turn the focus on fairy lights'),
}

# Which part of the square view of the set to show, 0 top to 1 bottom.
CROP = {'54': 0.95, '46': 0.6, '43': 0.6}


@lru_cache(None)
def font(name, size):
    return ImageFont.truetype(FONTS + name, size)


def ease(x):
    x = min(max(x, 0.0), 1.0)
    return x * x * (3 - 2 * x)


class Shot:
    def __init__(self, number):
        self.name = next(n for n in sorted(os.listdir('target/making')) if n.startswith(number + '_'))
        self.folder = f'target/making/{self.name}/'
        self.frames = len([f for f in os.listdir(self.folder) if f.startswith('film_')])
        self.title, self.how = TEXT[number]
        self.crop = CROP.get(number, 0.5)
        camera = json.load(open(f'docs/photos/{self.name}.json'))['shot']['camera']
        slit = camera['breaks']['slit_scan'] if camera['breaks']['enabled'] else 0
        self.seconds = camera['shutter'] + slit
        self.final = Image.open(f'docs/photos/{self.name}.jpg').convert('RGB')
        w, h = self.final.size
        k = min(W / w, (820 if h > w else 760) / h)
        self.size = (round(w * k), round(h * k))
        blurred = self.final.resize((108, 192)).filter(ImageFilter.GaussianBlur(9)).resize((W, H), Image.BICUBIC)
        self.backdrop = ImageEnhance.Brightness(blurred).enhance(0.3)

    @property
    def length(self):
        return self.frames + HOLD

    def time(self, k):
        t = k * self.seconds
        return f'{t:.2f} s' if self.seconds < 1 else f'{t:.1f} s'


def middle(draw, y, text, face, fill):
    draw.text((W / 2, y), text, font=face, fill=fill, anchor='mm')


def heading(draw, shot):
    size = 72
    while font('georgiab.ttf', size).getlength(shot.title) > 940:
        size -= 2
    middle(draw, TOP + 40, shot.title, font('georgiab.ttf', size), INK)
    middle(draw, TOP + 118, shot.how, font('segoeui.ttf', 42), DIM)


def reveal(shot, page, box, k, drift):
    """The finished photograph grows out of its place on the page."""
    w, h = shot.final.size
    wide = w / h > 2
    # Panoramas are too flat for a phone: go along them instead.
    full_h = 1000 if wide else min(W * h / w, 1210)
    full_w = full_h * w / h
    grow = 1 if wide else 1 + 0.05 * drift
    x0, y0, w0, h0 = box
    w1, h1 = full_w * grow, full_h * grow
    x1 = -(full_w - W) * ease(drift) if wide else (W - w1) / 2
    y1 = (STAGE + BOTTOM) / 2 - h1 / 2
    x, y, ww, hh = [a + (b - a) * k for a, b in zip((x0, y0, w0, h0), (x1, y1, w1, h1))]
    page.paste(shot.final.resize((round(ww), round(hh)), Image.LANCZOS), (round(x), round(y)))


def taking(shot, n):
    page = shot.backdrop.copy()
    n_film = min(n, shot.frames - 1)
    k = (n_film + 1) / shot.frames
    w, h = shot.size
    set_h = BOTTOM - STAGE - h - 14
    box = ((W - w) // 2, STAGE + set_h + 14, w, h)
    after = (n - shot.frames) / HOLD
    view = Image.open(f'{shot.folder}set_{n_film:03}.jpg').convert('RGB')
    size = max(set_h, W)
    top = round((W - set_h) * shot.crop) if set_h < W else 0
    view = view.resize((size, size)).crop(((size - W) // 2, top, (size + W) // 2, top + set_h))
    page.paste(view, (0, STAGE))
    draw = ImageDraw.Draw(page)
    if n < shot.frames:
        film = Image.open(f'{shot.folder}film_{n_film:03}.jpg').convert('RGB').resize((w, h), Image.LANCZOS)
        page.paste(film, box[:2])
        # Shutter open, and for how long.
        draw.rounded_rectangle((28, STAGE + 24, 312, STAGE + 88), 32, fill=(14, 14, 14))
        draw.ellipse((50, STAGE + 45, 72, STAGE + 67), fill=RED)
        draw.text((90, STAGE + 55), 'open  ' + shot.time(k), font=font('segoeuib.ttf', 34), fill=INK, anchor='lm')
        y = STAGE + set_h
        draw.rectangle((0, y, W, y + 13), fill=(30, 30, 30))
        draw.rectangle((0, y, W * k, y + 13), fill=RED)
    else:
        grown = ease(after * HOLD / 11)
        page = Image.blend(page, shot.backdrop, grown)
        reveal(shot, page, box, grown, after)
        draw = ImageDraw.Draw(page)
    heading(draw, shot)
    return page


def hook(shot, n):
    page = shot.backdrop.copy()
    reveal(shot, page, (0, 0, 1, 1), 1, n / HOOK)
    draw = ImageDraw.Draw(page)
    middle(draw, TOP + 40, 'This is one single photo.', font('georgiab.ttf', 72), INK)
    if n > 20:
        middle(draw, TOP + 118, 'Here is how it was taken', font('segoeui.ttf', 42), DIM)
    return page


def ending(shots, n):
    """All of them once more."""
    page = Image.new('RGB', (W, H), (16, 16, 16))
    draw = ImageDraw.Draw(page)
    side, gap = 455, 20
    for i, shot in enumerate(shots):
        w, h = shot.final.size
        k = max(side / w, 300 / h)
        small = shot.final.resize((round(w * k), round(h * k)), Image.LANCZOS)
        x, y = (small.width - side) // 2, round((small.height - 300) * (0.25 if h > w else 0.5))
        small = small.crop((x, y, x + side, y + 300))
        shown = ease((n - i * 2) / 8)
        page.paste(ImageEnhance.Brightness(small).enhance(shown), (75 + (i % 2) * (side + gap), 380 + i // 2 * (300 + gap)))
    middle(draw, TOP + 40, 'Reiteration', font('georgiab.ttf', 80), INK)
    middle(draw, TOP + 122, 'A virtual camera for long exposures in 3D', font('segoeui.ttf', 42), DIM)
    return page


def sound(shots, file):
    """Shutter clicks, a tone that rises while the film fills, a soft chord."""
    rate = 48000
    total = (HOOK + sum(s.length for s in shots) + END) / FPS
    out = np.zeros((int(total * rate) + rate, 2))
    rng = np.random.default_rng(4)

    def put(at, wave, pan=0.0):
        i = int(at * rate)
        wave = wave[:len(out) - i]
        out[i:i + len(wave), 0] += wave * (1 - pan) / 1.0
        out[i:i + len(wave), 1] += wave * (1 + pan) / 1.0

    def time(seconds):
        return np.arange(int(seconds * rate)) / rate

    def click(at, low):
        t = time(0.09)
        noise = np.convolve(rng.standard_normal(len(t)), np.ones(low) / low, 'same')
        put(at, 0.55 * noise * np.exp(-t * 90) + 0.25 * np.sin(2 * np.pi * 170 * t) * np.exp(-t * 60))

    def chord(at, notes, seconds, loud):
        t = time(seconds)
        shape = np.minimum(t / 0.02, 1) * np.exp(-t * 1.5) * np.minimum((seconds - t) / 0.2, 1)
        for i, note in enumerate(notes):
            f = 440 * 2 ** ((note - 57) / 12)
            tone = sum(np.sin(2 * np.pi * f * m * t + i) * a * np.exp(-t * m) for m, a in ((1, 1), (2, 0.4), (3, 0.15), (4.01, 0.06)))
            put(at, loud * tone * shape, (i - 1.5) * 0.3)

    chords = [(45, 57, 64, 71), (41, 57, 60, 67), (48, 55, 64, 74), (43, 59, 62, 69)]
    chord(0, chords[0], 3.2, 0.1)
    at = HOOK / FPS
    for i, shot in enumerate(shots):
        notes = chords[(i + 1) % 4]
        long = shot.frames / FPS
        click(at, 3)
        t = time(long)
        k = t / long
        for j, note in enumerate(notes[:3]):
            f = 440 * 2 ** ((note - 57) / 12)
            pad = np.sin(2 * np.pi * f * t + 0.6 * np.sin(2 * np.pi * (0.4 + j * 0.13) * t)) + 0.35 * np.sin(4 * np.pi * f * 1.002 * t)
            put(at, 0.055 * pad * (0.25 + 0.75 * k) * np.minimum(t / 0.15, 1) * np.minimum((long - t) / 0.05, 1), (j - 1) * 0.4)
        # A quiet clock, faster towards the end.
        beat = 0.0
        while beat < 1:
            t = time(0.03)
            put(at + beat * long, 0.05 * np.sin(2 * np.pi * 2100 * t) * np.exp(-t * 200), 0.3)
            beat += (0.5 - 0.3 * beat) / long
        click(at + long, 6)
        chord(at + long, notes, 2.4, 0.13)
        at += shot.length / FPS
    chord(at, chords[0], END / FPS + 0.8, 0.13)
    out = out[:int(total * rate)]
    fade = int(0.6 * rate)
    out[-fade:] *= np.linspace(1, 0, fade)[:, None]
    out = np.tanh(out / np.abs(out).max() * 1.1) * 0.8
    with wave.open(file, 'wb') as f:
        f.setnchannels(2); f.setsampwidth(2); f.setframerate(rate)
        f.writeframes((out * 32767).astype('<i2').tobytes())


def make(name, numbers, still=None):
    shots = [Shot(n) for n in numbers]
    plan = [(hook, shots[0], n) for n in range(HOOK)]
    plan += [(taking, s, n) for s in shots for n in range(s.length)]
    plan += [(ending, shots, n) for n in range(END)]
    draw = lambda job: job[0](job[1], job[2])
    os.makedirs('videos', exist_ok=True)
    if still is not None:
        draw(plan[int(still * FPS)]).save(f'videos/{name}_{still}.jpg', quality=90)
        return
    track = f'target/making/{name}.wav'
    sound(shots, track)
    command = ['ffmpeg', '-y', '-loglevel', 'error', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{W}x{H}', '-r', str(FPS), '-i', '-', '-i', track,
               '-vf', 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p', '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709',
               '-c:v', 'libx264', '-preset', 'medium', '-crf', '19', '-maxrate', '16M', '-bufsize', '32M', '-af', 'loudnorm=I=-16:TP=-1.5:LRA=11', '-ar', '48000', '-c:a', 'aac', '-b:a', '192k', '-shortest', '-movflags', '+faststart', f'videos/{name}.mp4']
    encoder = subprocess.Popen(command, stdin=subprocess.PIPE)
    with ThreadPoolExecutor(6) as pool:
        for i in range(0, len(plan), 48):
            for page in pool.map(draw, plan[i:i + 48]):
                encoder.stdin.write(page.tobytes())
    encoder.stdin.close()
    assert encoder.wait() == 0
    print(f'videos/{name}.mp4: {len(plan) / FPS:.1f} s')


if __name__ == '__main__':
    args = sys.argv[1:]
    still = float(args[args.index('--still') + 1]) if '--still' in args else None
    wanted = [a for a in args[:1] if a.isdigit()]
    for i, (name, numbers) in enumerate(VIDEOS):
        if not wanted or i + 1 == int(wanted[0]):
            make(name, numbers, still)
