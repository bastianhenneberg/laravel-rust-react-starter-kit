import AvatarCropDialog from '@/components/avatar-crop-dialog';
import { render, screen } from '@testing-library/react';
import { expect, it, vi } from 'vite-plus/test';

import { setPage } from '../page';

// The Content Security Policy refuses a <style> without the nonce, and react-easy-crop injects one unless told not
// to; its stylesheet comes with the page's CSS instead. (Radix's scroll lock adds one too, with the nonce app.tsx
// hands it.)
it('opens the cropper without adding a stylesheet of its own', async () => {
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:picture');
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    setPage('en');

    render(<AvatarCropDialog file={new File(['picture'], 'me.png', { type: 'image/png' })} onClose={() => {}} />);

    expect(await screen.findByRole('dialog')).toBeDefined();
    await vi.waitFor(() => expect(document.querySelector('img[src="blob:picture"]')).not.toBeNull());
    const injected = [...document.querySelectorAll('style')].filter((style) =>
        style.textContent?.includes('reactEasyCrop'),
    );
    expect(injected).toHaveLength(0);
});
