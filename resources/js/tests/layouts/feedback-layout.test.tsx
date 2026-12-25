import FeedbackLayout from '@/layouts/feedback-layout';
import { act, render } from '@testing-library/react';
import { toast } from 'sonner';
import { beforeEach, describe, expect, it, vi } from 'vite-plus/test';

import { locales, setPage, text } from '../page';

const saved = { toast: { type: 'success', message: 'Profile saved.' } };
const guest = { auth: { user: null } };

function flashed(flash: Record<string, unknown>) {
    act(() => {
        document.dispatchEvent(new CustomEvent('inertia:flash', { detail: { flash } }));
    });
}

describe.each(locales)('the toasts (%s)', (locale) => {
    beforeEach(() => {
        vi.spyOn(toast, 'success').mockImplementation(() => 1);
    });

    it('shows the toast flashed to the first page once, though its flash event follows', () => {
        setPage(locale, guest, saved);
        render(<FeedbackLayout>{null}</FeedbackLayout>);
        expect(toast.success).toHaveBeenCalledTimes(1);
        flashed(saved);

        expect(toast.success).toHaveBeenCalledTimes(1);
        expect(toast.success).toHaveBeenCalledWith(text(locale, 'Profile saved.'));
    });

    // The project page loads its team in a second request, which brings the same flash as a new object.
    it('shows a toast once when the page loads its deferred props', () => {
        setPage(locale, guest);
        const { rerender } = render(<FeedbackLayout>{null}</FeedbackLayout>);
        setPage(locale, guest, saved);
        rerender(<FeedbackLayout>{null}</FeedbackLayout>);
        flashed(saved);
        setPage(locale, guest, { ...saved });
        rerender(<FeedbackLayout>{null}</FeedbackLayout>);

        expect(toast.success).toHaveBeenCalledTimes(1);
    });

    it('shows each visit its own toast, the same message too, in the language of the page it arrives on', () => {
        setPage(locale, guest);
        render(<FeedbackLayout>{null}</FeedbackLayout>);
        const other = locale === 'de' ? 'en' : 'de';
        setPage(other, guest, saved);
        flashed(saved);
        flashed({ ...saved });

        expect(toast.success).toHaveBeenCalledTimes(2);
        expect(toast.success).toHaveBeenLastCalledWith(text(other, 'Profile saved.'));
    });
});
