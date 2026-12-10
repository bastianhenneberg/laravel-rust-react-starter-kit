import { render, screen } from '@testing-library/react';
import { setNonce } from 'get-nonce';
import { expect, it } from 'vite-plus/test';

import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '@/components/ui/select';

// The open list adds a <style> that hides its scrollbar; under the Content Security Policy only a style with the
// request's nonce applies, and one without it is refused and reported on every opening.
it('gives the style of its open list the nonce of the request', async () => {
    setNonce('nonce-of-the-request');

    render(
        <Select defaultOpen defaultValue="active">
            <SelectTrigger aria-label="Status">
                <SelectValue />
            </SelectTrigger>
            <SelectContent>
                <SelectItem value="active">Active</SelectItem>
                <SelectItem value="locked">Locked</SelectItem>
            </SelectContent>
        </Select>,
    );

    expect(await screen.findByRole('listbox')).toBeDefined();
    const styles = [...document.querySelectorAll('style')].filter((style) =>
        style.textContent?.includes('data-radix-select-viewport'),
    );
    expect(styles).toHaveLength(1);
    expect(styles[0].nonce || styles[0].getAttribute('nonce')).toBe('nonce-of-the-request');
});
