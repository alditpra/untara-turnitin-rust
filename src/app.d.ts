// See https://svelte.dev/docs/kit/types#app.d.ts
// for information about these interfaces
declare global {
	namespace App {
		// interface Error {}
		// interface Locals {}
		// interface PageData {}
		// interface PageState {}
		// interface Platform {}
	}

	interface GoogleCredentialResponse {
		credential: string;
		select_by?: string;
	}

	interface Window {
		google?: {
			accounts: {
				id: {
					initialize: (config: {
						client_id: string;
						callback: (response: GoogleCredentialResponse) => void;
						auto_select?: boolean;
						cancel_on_tap_outside?: boolean;
					}) => void;
					renderButton: (
						parent: HTMLElement,
						options: {
							theme?: 'outline' | 'filled_blue' | 'filled_black';
							size?: 'large' | 'medium' | 'small';
							text?: 'signin_with' | 'signup_with' | 'continue_with' | 'signin';
							shape?: 'rectangular' | 'pill' | 'circle' | 'square';
							width?: number;
							locale?: string;
						}
					) => void;
					prompt: () => void;
					disableAutoSelect: () => void;
				};
			};
		};
	}
}

export {};
