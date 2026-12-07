import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { expect, it, vi } from 'vite-plus/test';

const sha256 = (text: string) => createHash('sha256').update(text).digest('base64');

// Sonner adds its stylesheet as a <style> without a nonce, which the Content Security Policy allows only by the
// hash of its text. It appends the element first and fills it afterwards, so the browser checks it once empty and
// once with the CSS: the policy needs both hashes. An update that changes either turns this test red instead of
// leaving the toasts unstyled.
it('allows exactly the styles Sonner inserts', async () => {
    const appended: string[] = [];
    const append = vi.spyOn(document.head, 'appendChild').mockImplementation(function <T extends Node>(
        this: HTMLHeadElement,
        node: T,
    ): T {
        appended.push(node.textContent ?? '');
        return Node.prototype.appendChild.call(this, node) as T;
    });

    await import('sonner');
    append.mockRestore();

    const style = [...document.head.querySelectorAll('style')].find((element) =>
        element.textContent?.includes('[data-sonner-toaster]'),
    );
    const policy = readFileSync('src/http/security_headers.rs', 'utf8');

    expect(appended).toContain('');
    expect(style).toBeDefined();
    expect(policy).toContain(`SONNER_STYLES: &str = "${sha256(style?.textContent ?? '')}"`);
    expect(policy).toContain(`EMPTY_STYLE: &str = "${sha256('')}"`);
});
