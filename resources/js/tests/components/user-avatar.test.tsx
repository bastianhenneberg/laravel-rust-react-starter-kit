import { cleanup, render } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import { UserAvatar } from '@/components/user-avatar';

describe('UserAvatar', () => {
    it.each([
        ['Ada Lovelace', 'AL'],
        ['Ada (Test)', 'AT'],
        ['(Wartung)', 'W'],
        ['  ada  ', 'A'],
        ['Ölga 🚀 Ünal', 'ÖÜ'],
        ['🚀 Import 2', 'I2'],
        ['🚀 -', ''],
    ])('shows the initials of “%s” as “%s”', (name, initials) => {
        const { container } = render(<UserAvatar name={name} src={null} />);

        expect(container.textContent).toBe(initials);
        cleanup();
    });
});
