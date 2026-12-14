import { render, screen } from '@testing-library/react';
import { expect, it } from 'vite-plus/test';

import { TextField } from '@/components/text-field';

it('names the input by its label, describes it by its hint and marks it invalid with an error', () => {
    const { rerender } = render(<TextField id="name" label="Name" hint="As others see it." />);
    const input = screen.getByRole('textbox', { name: 'Name' });

    expect(input.getAttribute('aria-describedby')).toBe('name_hint');
    expect(document.getElementById('name_hint')?.textContent).toBe('As others see it.');
    expect(input.getAttribute('aria-invalid')).toBeNull();

    rerender(<TextField id="name" label="Name" error="The name is required." />);

    expect(input.getAttribute('aria-invalid')).toBe('true');
    expect(input.getAttribute('aria-describedby')).toBeNull();
    expect(screen.getByText('The name is required.')).toBeTruthy();
});
