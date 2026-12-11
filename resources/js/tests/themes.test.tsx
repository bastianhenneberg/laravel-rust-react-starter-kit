import { badgeVariants } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { Calendar } from '@/components/ui/calendar';
import { cn } from 'cn';
import { render, screen } from '@testing-library/react';
import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vite-plus/test';

// WCAG 2.2 SC 1.4.11: what identifies a control needs 3:1 against the surface around it. A control's boundary is
// --input, drawn either as a fill at some opacity or as a border; the class here must stay in the component.
const boundaries = {
    checkbox: { class: 'border-input', opacity: 1 },
    'radio-group': { class: 'border-input', opacity: 1 },
    switch: { class: 'data-unchecked:bg-input/90', opacity: 0.9 },
    slider: { class: 'bg-input/90', opacity: 0.9 },
    input: { class: 'border-input', opacity: 1 },
    textarea: { class: 'border-input', opacity: 1 },
    select: { class: 'border-input', opacity: 1 },
    'input-otp': { class: 'border-input', opacity: 1 },
};

const surfaces = ['background', 'card', 'popover', 'sidebar'];

// A focus indicator drawn half transparent stays below 3:1; it may only add to a solid border beside it. A source line
// is checked as it stands where it rings in --ring; a variant that recolours the focus leaves the border's width to
// its component, so the components are checked with their classes merged.
const focusSources = globSync(['resources/js/**/*.tsx', 'resources/css/*.css', 'packages/*/js/**/*.tsx'])
    .filter((path) => !path.includes('/tests/'))
    .flatMap((path) =>
        readFileSync(path, 'utf8')
            .split('\n')
            .map((line, index) => ({ at: `${path}:${index + 1}`, classes: line.split(/[\s'"`;]+/) })),
    )
    .filter(({ classes }) => classes.some((name) => isTranslucentFocus(name) && /-ring\/\d+$/.test(name)));

function isTranslucentFocus(name: string) {
    const inRing = /(?:^|:)(?:ring|outline)-ring\/\d+$/.test(name) && !name.startsWith('hover:');
    const inDestructive = /(?:^|:)(?:ring|outline|border)-destructive\/\d+$/.test(name);
    const borderInRing = /(?:^|:)border-ring\/\d+$/.test(name);

    return inRing || (name.includes('focus') && (inDestructive || borderInRing));
}

// A border shows the focus only where the element has a border at all: a width under the same variants, and no
// `border-0` or `border-none` that applies whenever the focus does (`file:border-0` styles another part). The border
// of an invalid field marks the error, not the focus.
function hasSolidFocusBorder(classes: string[]) {
    const variant = (name: string) => name.slice(0, name.lastIndexOf(':') + 1);
    const applies = (name: string, focus: string) => variant(focus).startsWith(variant(name));

    return classes
        .filter((name) => /(?:^|:)border-(?:ring|destructive)$/.test(name) && !/(?:^|:)aria-/.test(name))
        .some(
            (focus) =>
                classes.some(
                    (name) => /(?:^|:)border(?:-[xytrbl])?(?:-[1-9]\d*)?$/.test(name) && applies(name, focus),
                ) && !classes.some((name) => /(?:^|:)border-(?:0|none)$/.test(name) && applies(name, focus)),
        );
}

function translucentWithoutSolidBorder(className: string) {
    const classes = className.split(' ');

    return hasSolidFocusBorder(classes) ? [] : classes.filter(isTranslucentFocus);
}

type Rgb = [number, number, number];
type Color = { rgb: Rgb; alpha: number };

// OKLCH to sRGB after Björn Ottosson's OKLab, the conversion CSS Color 4 specifies.
function oklch(value: string): Color {
    const match = /oklch\(([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+)%)?\)/.exec(value);

    if (!match) {
        throw new Error(`not an oklch colour: ${value}`);
    }

    const [lightness, chroma, hue] = [1, 2, 3].map((group) => Number(match[group]));
    const a = chroma * Math.cos((hue * Math.PI) / 180);
    const b = chroma * Math.sin((hue * Math.PI) / 180);
    const l = (lightness + 0.3963377774 * a + 0.2158037573 * b) ** 3;
    const m = (lightness - 0.1055613458 * a - 0.0638541728 * b) ** 3;
    const s = (lightness - 0.0894841775 * a - 1.291485548 * b) ** 3;
    const linear: Rgb = [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ];
    const encode = (channel: number) => {
        const clamped = Math.min(1, Math.max(0, channel));

        return clamped <= 0.0031308 ? 12.92 * clamped : 1.055 * clamped ** (1 / 2.4) - 0.055;
    };

    return { rgb: linear.map(encode) as Rgb, alpha: match[4] === undefined ? 1 : Number(match[4]) / 100 };
}

// The browser blends a translucent colour over the surface in sRGB.
function over(color: Color, opacity: number, surface: Rgb): Rgb {
    const alpha = color.alpha * opacity;

    return color.rgb.map((channel, index) => channel * alpha + surface[index] * (1 - alpha)) as Rgb;
}

// WCAG 2.2, "contrast ratio" and "relative luminance".
function contrast(first: Rgb, second: Rgb) {
    const luminance = (rgb: Rgb) => {
        const [r, g, b] = rgb.map((channel) =>
            channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4,
        );

        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    const [lighter, darker] = [luminance(first), luminance(second)].sort((x, y) => y - x);

    return (lighter + 0.05) / (darker + 0.05);
}

function tokens(block: string) {
    return Object.fromEntries(
        [...block.matchAll(/--([\w-]+):\s*(oklch\([^)]*\))/g)].map(([, name, value]) => [name, value]),
    );
}

const themes = globSync('resources/css/themes/*.css').flatMap((path) => {
    const blocks = [...readFileSync(path, 'utf8').matchAll(/([^{}]+)\{([^}]*)\}/g)];

    return blocks.map(([, selector, body]) => ({
        name: `${path.split('/').pop()} ${selector.includes('.dark') ? 'dark' : 'light'}`,
        tokens: tokens(body),
    }));
});

describe('controls and their focus stand out from their surface (WCAG 1.4.11)', () => {
    it.each(Object.entries(boundaries))('%s draws its boundary with --input', (component, boundary) => {
        const source = readFileSync(`resources/js/components/ui/${component}.tsx`, 'utf8');

        expect(source.split(/[\s'"]/)).toContain(boundary.class);
    });

    it.each(themes)('$name: the controls', ({ tokens }) => {
        const input = oklch(tokens.input);

        for (const surface of surfaces) {
            const behind = oklch(tokens[surface]).rgb;

            for (const [component, boundary] of Object.entries(boundaries)) {
                const ratio = contrast(over(input, boundary.opacity, behind), behind);

                expect(ratio, `${component} on --${surface}`).toBeGreaterThanOrEqual(3);
            }
        }
    });

    it.each(themes)('$name: the focus ring', ({ tokens }) => {
        for (const surface of surfaces) {
            const behind = oklch(tokens[surface]).rgb;

            expect(contrast(oklch(tokens.ring).rgb, behind), `--ring on --${surface}`).toBeGreaterThanOrEqual(3);
        }

        expect(contrast(oklch(tokens['sidebar-ring']).rgb, oklch(tokens.sidebar).rgb)).toBeGreaterThanOrEqual(3);
    });

    it.each(themes)('$name: the placeholder of a field (WCAG 1.4.3)', ({ name, tokens }) => {
        const placeholder = oklch(tokens['muted-foreground']).rgb;

        for (const surface of surfaces) {
            const behind = oklch(tokens[surface]).rgb;
            const field = name.endsWith('dark') ? over(oklch(tokens.input), 0.3, behind) : behind;

            expect(contrast(placeholder, field), `on --${surface}`).toBeGreaterThanOrEqual(4.5);
        }
    });

    it('draws no focus ring half transparent without a solid one beside it', () => {
        const alone = focusSources.filter(({ classes }) => !hasSolidFocusBorder(classes));

        expect(alone.map(({ at }) => at)).toEqual([]);
    });

    it.each(['default', 'outline', 'secondary', 'ghost', 'destructive', 'link'] as const)(
        'rings a focused %s button solidly',
        (variant) => {
            expect(translucentWithoutSolidBorder(cn(buttonVariants({ variant })))).toEqual([]);
            expect(translucentWithoutSolidBorder(cn(badgeVariants({ variant })))).toEqual([]);
        },
    );

    // A day is a Button whose own focus ring and border reach it too, merged with the calendar's classes.
    it('rings a focused calendar day solidly, the button it is made of included', () => {
        render(<Calendar mode="single" />);

        expect(translucentWithoutSolidBorder(screen.getByRole('button', { name: /today/i }).className)).toEqual([]);
    });

    // Month and year are native selects drawn invisible over their label, so their own outline never shows.
    it('rings the label of a focused month or year select in the calendar', () => {
        render(<Calendar mode="single" captionLayout="dropdown" />);
        const selects = screen.getAllByRole('combobox');

        expect(selects).toHaveLength(2);
        for (const select of selects) {
            const label = select.parentElement?.className.split(' ') ?? [];

            expect(label).toEqual(
                expect.arrayContaining(['has-focus-visible:ring-[3px]', 'has-focus-visible:ring-ring']),
            );
        }
    });
});
