import { useForm } from '@inertiajs/react';
import { useState } from 'react';

// A change made on its own, apart from the form around it, once a dialog confirmed it.
export function useConfirmedChange() {
    const form = useForm({});
    const [asking, setAsking] = useState(false);

    return {
        asking,
        processing: form.processing,
        ask: () => setAsking(true),
        cancel: () => setAsking(false),
        send: (method: 'post' | 'delete', url: string) =>
            form[method](url, { preserveScroll: true, onFinish: () => setAsking(false) }),
    };
}
