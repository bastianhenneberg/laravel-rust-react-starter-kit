import { useForm } from '@inertiajs/react';
import { useState } from 'react';

// A change made on its own, apart from the form around it, once a dialog confirmed it. `subject` is what the dialog
// asks about, such as one row of a table; where there is only one thing to ask about, it is `true`.
export function useConfirmedChange<Subject = true>() {
    const form = useForm({});
    const [subject, setSubject] = useState<Subject | null>(null);

    return {
        subject,
        asking: subject !== null,
        processing: form.processing,
        ask: (about: Subject) => setSubject(about),
        cancel: () => setSubject(null),
        send: (method: 'post' | 'put' | 'delete', url: string) =>
            form[method](url, { preserveScroll: true, onFinish: () => setSubject(null) }),
    };
}
