// The four remotes that show the key light: what each is showing and the colour its keys take.
const stills = import.meta.glob<string>('../assets/lights/*.webp', { query: '?url', import: 'default', eager: true });
const still = (file: string) => stills[`../assets/lights/${file}.webp`];

export const lights = [
  { name: 'Late Night with the Devil playing', short: 'Late Night with the Devil', colour: '#E8343A', still: still('late-night') },
  { name: 'Toy Story playing', short: 'Toy Story', colour: '#2E7BFF', still: still('toy-story') },
  { name: 'The Matrix playing', short: 'The Matrix', colour: '#4CD137', still: still('matrix') },
  { name: 'the PlayStation input', short: 'The PlayStation input', colour: '#2E7BFF', still: still('playstation') },
];
